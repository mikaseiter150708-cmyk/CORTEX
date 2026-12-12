//! Mode choice (05 §2.1): `settings.memory.mode` globally, an override per step in
//! `settings.memory.step_models`, and on top the cap of every space (`spaces.ai_access`). A conversation
//! whose records lie in several spaces runs in the strictest mode of all of them.
//!
//! Everything here is pure; only [`MemorySettings::load`] reads the store.

use crate::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How memory building may use language models. Ordered by strictness: `Api < Local < NoAi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A remote provider chosen by the owner.
    Api,
    /// A model on this machine (Ollama on a loopback address).
    Local,
    /// No language model at all.
    NoAi,
}

impl Mode {
    /// The stored spelling (`api`, `local`, `no_ai`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Local => "local",
            Self::NoAi => "no_ai",
        }
    }

    /// Parse the stored spelling.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "api" => Some(Self::Api),
            "local" => Some(Self::Local),
            "no_ai" => Some(Self::NoAi),
            _ => None,
        }
    }
}

/// Where a payload would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Off this machine.
    Remote,
    /// A model on this machine.
    Local,
}

/// `spaces.ai_access`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiAccess {
    /// As set globally.
    All,
    /// Local models only, never a remote provider.
    LocalOnly,
    /// No language model, not even a local one (local embeddings stay allowed).
    None,
}

impl AiAccess {
    /// Parse the stored spelling; anything unknown is the strictest value.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        match s {
            "all" => Self::All,
            "local_only" => Self::LocalOnly,
            _ => Self::None,
        }
    }

    /// The stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::LocalOnly => "local_only",
            Self::None => "none",
        }
    }

    /// May a record of such a space go to `target`?
    #[must_use]
    pub fn allows(self, target: Target) -> bool {
        match (self, target) {
            (Self::All, _) | (Self::LocalOnly, Target::Local) => true,
            (Self::LocalOnly, Target::Remote) | (Self::None, _) => false,
        }
    }
}

/// The mode allowed for records of one space (table of §2.1). `local_available` says whether a local
/// model can be reached; without one, `local` falls to `no_ai`. The result is never less strict than
/// `mode`: a space cannot switch AI on that the owner switched off.
#[must_use]
pub fn cap(mode: Mode, access: AiAccess, local_available: bool) -> Mode {
    let local_or_none = if local_available {
        Mode::Local
    } else {
        Mode::NoAi
    };
    match (access, mode) {
        (AiAccess::None, _) | (_, Mode::NoAi) => Mode::NoAi,
        (AiAccess::All, Mode::Api) => Mode::Api,
        (AiAccess::All | AiAccess::LocalOnly, Mode::Local) | (AiAccess::LocalOnly, Mode::Api) => {
            local_or_none
        }
    }
}

/// The strictest of several modes; `None` when there are none.
#[must_use]
pub fn strictest<I: IntoIterator<Item = Mode>>(modes: I) -> Option<Mode> {
    modes.into_iter().max()
}

/// The mode of one unit of work (a conversation, a window) whose records lie in spaces with the given
/// access values: the strictest cap of all of them. A unit without records keeps `mode` (capped only by
/// the availability of a local model).
#[must_use]
pub fn unit_mode<I: IntoIterator<Item = AiAccess>>(
    mode: Mode,
    accesses: I,
    local_available: bool,
) -> Mode {
    strictest(
        accesses
            .into_iter()
            .map(|a| cap(mode, a, local_available))
            .chain(std::iter::once(cap(mode, AiAccess::All, local_available))),
    )
    .unwrap_or(Mode::NoAi)
}

/// The two model tiers of §2.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// The strong model (`tier_extract`).
    Extract,
    /// The cheap model (`tier_light`).
    Light,
}

/// One entry of `settings.memory.step_models`: what the owner set for a single step. Every field is
/// optional; a missing one means "as set globally".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepChoice {
    /// Mode for this step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    /// Provider name (`anthropic`, `openai`, `ollama`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Model id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Tier, when the step should not use its default tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<Tier>,
}

/// `settings.memory.mode` and `settings.memory.step_models`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySettings {
    /// The global mode. Until the owner chooses, it is `no_ai`.
    pub mode: Mode,
    /// Overrides per step (`jobs.type` of the step).
    pub steps: BTreeMap<String, StepChoice>,
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self {
            mode: Mode::NoAi,
            steps: BTreeMap::new(),
        }
    }
}

impl MemorySettings {
    /// From the stored JSON values. A missing or unreadable mode is `no_ai`; an unreadable override of
    /// a step makes that step `no_ai` (never looser than what was written).
    #[must_use]
    pub fn from_values(
        mode: Option<&serde_json::Value>,
        step_models: Option<&serde_json::Value>,
    ) -> Self {
        let mode = mode
            .and_then(serde_json::Value::as_str)
            .and_then(Mode::parse)
            .unwrap_or(Mode::NoAi);
        let mut steps = BTreeMap::new();
        if let Some(serde_json::Value::Object(map)) = step_models {
            for (step, v) in map {
                let choice =
                    serde_json::from_value::<StepChoice>(v.clone()).unwrap_or(StepChoice {
                        mode: Some(Mode::NoAi),
                        ..StepChoice::default()
                    });
                steps.insert(step.clone(), choice);
            }
        }
        Self { mode, steps }
    }

    /// Read both keys from `settings`.
    pub fn load(conn: &Connection) -> Result<Self> {
        let mode = crate::db::get_setting(conn, "memory.mode")?;
        let steps = crate::db::get_setting(conn, "memory.step_models")?;
        Ok(Self::from_values(mode.as_ref(), steps.as_ref()))
    }

    /// The mode set for `step`, before any space cap.
    #[must_use]
    pub fn step_mode(&self, step: &str) -> Mode {
        self.steps
            .get(step)
            .and_then(|c| c.mode)
            .unwrap_or(self.mode)
    }

    /// The mode in which `step` may process a unit whose records lie in spaces with these access values.
    #[must_use]
    pub fn resolve<I: IntoIterator<Item = AiAccess>>(
        &self,
        step: &str,
        accesses: I,
        local_available: bool,
    ) -> Mode {
        unit_mode(self.step_mode(step), accesses, local_available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use AiAccess as A;
    use Mode as M;

    #[test]
    fn cap_table_of_2_1() {
        // (global, access, local model reachable) -> allowed mode
        let table = [
            (M::Api, A::All, true, M::Api),
            (M::Api, A::All, false, M::Api),
            (M::Api, A::LocalOnly, true, M::Local),
            (M::Api, A::LocalOnly, false, M::NoAi),
            (M::Api, A::None, true, M::NoAi),
            (M::Api, A::None, false, M::NoAi),
            (M::Local, A::All, true, M::Local),
            (M::Local, A::All, false, M::NoAi),
            (M::Local, A::LocalOnly, true, M::Local),
            (M::Local, A::LocalOnly, false, M::NoAi),
            (M::Local, A::None, true, M::NoAi),
            (M::NoAi, A::All, true, M::NoAi),
            (M::NoAi, A::LocalOnly, true, M::NoAi),
            (M::NoAi, A::None, true, M::NoAi),
        ];
        for (mode, access, local, want) in table {
            assert_eq!(
                cap(mode, access, local),
                want,
                "{mode:?} {access:?} local={local}"
            );
            // a cap never loosens what the owner set
            assert!(cap(mode, access, local) >= mode);
        }
    }

    #[test]
    fn a_conversation_over_several_spaces_takes_the_strictest_mode() {
        let table: [(&[A], bool, M); 7] = [
            (&[A::All, A::All], true, M::Api),
            (&[A::All, A::LocalOnly], true, M::Local),
            (&[A::All, A::LocalOnly], false, M::NoAi),
            (&[A::LocalOnly, A::None], true, M::NoAi),
            (&[A::All, A::None, A::All], true, M::NoAi),
            (&[], true, M::Api),
            (&[A::LocalOnly], true, M::Local),
        ];
        for (accesses, local, want) in table {
            assert_eq!(
                unit_mode(M::Api, accesses.iter().copied(), local),
                want,
                "{accesses:?}"
            );
        }
        assert_eq!(strictest([M::Local, M::Api, M::NoAi]), Some(M::NoAi));
        assert_eq!(strictest([M::Local, M::Api]), Some(M::Local));
        assert_eq!(strictest(std::iter::empty()), None);
    }

    #[test]
    fn access_and_targets() {
        assert!(A::All.allows(Target::Remote) && A::All.allows(Target::Local));
        assert!(!A::LocalOnly.allows(Target::Remote) && A::LocalOnly.allows(Target::Local));
        assert!(!A::None.allows(Target::Remote) && !A::None.allows(Target::Local));
        assert_eq!(A::parse("all"), A::All);
        assert_eq!(A::parse("local_only"), A::LocalOnly);
        assert_eq!(A::parse("none"), A::None);
        assert_eq!(A::parse("anything else"), A::None);
        for m in [M::Api, M::Local, M::NoAi] {
            assert_eq!(Mode::parse(m.as_str()), Some(m));
        }
    }

    #[test]
    fn settings_default_to_no_ai_and_steps_override() {
        assert_eq!(MemorySettings::from_values(None, None).mode, M::NoAi);
        assert_eq!(
            MemorySettings::from_values(Some(&json!("cloud")), None).mode,
            M::NoAi
        );
        let s = MemorySettings::from_values(
            Some(&json!("api")),
            Some(&json!({
                "write_notes": {"mode": "local", "model": "qwen2.5:14b"},
                "classify": {"tier": "light"},
                "run_schema": {"mode": "no_ai"},
                "broken": {"mode": "sometimes"}
            })),
        );
        let table = [
            ("classify", A::All, M::Api),
            ("write_notes", A::All, M::Local),
            ("write_notes", A::None, M::NoAi),
            ("run_schema", A::All, M::NoAi),
            ("detect_lessons", A::LocalOnly, M::Local),
            ("broken", A::All, M::NoAi),
        ];
        for (step, access, want) in table {
            assert_eq!(s.resolve(step, [access], true), want, "{step}");
        }
        assert_eq!(s.steps["write_notes"].model.as_deref(), Some("qwen2.5:14b"));
        assert_eq!(s.steps["classify"].tier, Some(Tier::Light));
        // a step override may also loosen the global mode; the space cap still applies after it
        let s = MemorySettings::from_values(
            Some(&json!("no_ai")),
            Some(&json!({"detect_lessons": {"mode": "api"}})),
        );
        assert_eq!(s.resolve("detect_lessons", [A::All], true), M::Api);
        assert_eq!(s.resolve("detect_lessons", [A::LocalOnly], true), M::Local);
        assert_eq!(s.resolve("classify", [A::All], true), M::NoAi);
    }
}
