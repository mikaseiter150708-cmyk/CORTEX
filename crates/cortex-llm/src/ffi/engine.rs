//! What runs the model: llama.cpp through the C shim (`engine` feature), or — debug builds only — a
//! scripted stand-in for the life-cycle tests of the helper and the service.
#![allow(
    unsafe_code,
    reason = "the C interface of llama.cpp (shim/cx_shim.cpp); each call is wrapped once here"
)]

use cortex_llm::proto::Turn;

/// What the loaded model is.
#[derive(Debug, Clone, Copy)]
pub struct Info {
    /// Context length.
    pub n_ctx: u32,
    /// Bytes of the weights.
    pub model_bytes: u64,
    /// Parameters.
    pub params: u64,
}

/// One finished generation.
#[derive(Debug, Clone)]
pub struct Generated {
    /// Text.
    pub text: String,
    /// Prompt tokens.
    pub tokens_in: u64,
    /// Output tokens.
    pub tokens_out: u64,
    /// Stopped at the output limit.
    pub max_tokens: bool,
}

/// A model behind one interface.
pub trait Engine {
    /// Size and context.
    fn info(&self) -> Info;
    /// Tokens of a plain text.
    fn count(&self, text: &str) -> u64;
    /// The chat as the model's template writes it, ending where the assistant starts.
    fn template(&self, name: &str, turns: &[Turn]) -> Option<String>;
    /// Generate; `piece` gets the bytes as they come and may stop it by returning `false`.
    fn generate(
        &mut self,
        prompt: &str,
        grammar: Option<&str>,
        max_tokens: u32,
        temperature: f64,
        piece: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Generated, String>;
}

/// The stand-in: counts words, answers `{}` (or `CORTEX_LLM_TEST_REPLY`), echoes nothing of the
/// prompt.
struct TestEngine;

impl Engine for TestEngine {
    fn info(&self) -> Info {
        Info {
            n_ctx: 8192,
            model_bytes: 0,
            params: 0,
        }
    }
    fn count(&self, text: &str) -> u64 {
        u64::try_from(text.split_whitespace().count()).unwrap_or(u64::MAX)
    }
    fn template(&self, _name: &str, turns: &[Turn]) -> Option<String> {
        Some(
            turns
                .iter()
                .map(|t| format!("<{}>{}", t.role, t.content))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
    fn generate(
        &mut self,
        prompt: &str,
        _grammar: Option<&str>,
        max_tokens: u32,
        _temperature: f64,
        piece: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Generated, String> {
        let text = std::env::var("CORTEX_LLM_TEST_REPLY").unwrap_or_else(|_| "{}".into());
        let delay = std::env::var("CORTEX_LLM_TEST_DELAY_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        for ch in text.split_inclusive(' ') {
            if delay > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            if !piece(ch.as_bytes()) {
                break;
            }
        }
        Ok(Generated {
            tokens_in: self.count(prompt),
            tokens_out: self.count(&text).min(u64::from(max_tokens)),
            text,
            max_tokens: false,
        })
    }
}

/// The stand-in engine (only reachable with `--test-engine`, which a release build rejects).
pub fn boxed_test() -> Box<dyn Engine> {
    Box::new(TestEngine)
}

/// Load a GGUF file with llama.cpp.
#[cfg(feature = "engine")]
pub fn load(path: &str, n_ctx: u32, kv_q8: bool, batch: u32) -> Result<Box<dyn Engine>, String> {
    llama::Llama::load(path, n_ctx, kv_q8, batch).map(|e| Box::new(e) as Box<dyn Engine>)
}

/// Without the `engine` feature there is no model runtime in this binary.
#[cfg(not(feature = "engine"))]
pub fn load(
    _path: &str,
    _n_ctx: u32,
    _kv_q8: bool,
    _batch: u32,
) -> Result<Box<dyn Engine>, String> {
    Err("load_failed".into())
}

#[cfg(feature = "engine")]
mod llama {
    use super::{Engine, Generated, Info, Turn};
    use std::ffi::{c_char, c_void, CString};

    #[repr(C)]
    pub struct CxEngine {
        _private: [u8; 0],
    }

    type PieceFn = extern "C" fn(user: *mut c_void, piece: *const c_char, len: i32) -> i32;

    extern "C" {
        fn cx_backend_init();
        fn cx_load(
            path: *const c_char,
            n_ctx: i32,
            n_batch: i32,
            n_gpu_layers: i32,
            kv_q8: i32,
            n_threads: i32,
            err: *mut c_char,
            err_len: i32,
        ) -> *mut CxEngine;
        fn cx_free(e: *mut CxEngine);
        fn cx_n_ctx(e: *const CxEngine) -> i32;
        fn cx_model_size(e: *const CxEngine) -> u64;
        fn cx_model_params(e: *const CxEngine) -> u64;
        fn cx_count(e: *const CxEngine, text: *const c_char, len: i32) -> i32;
        fn cx_template(
            tmpl: *const c_char,
            roles: *const *const c_char,
            contents: *const *const c_char,
            n: i32,
            buf: *mut c_char,
            buf_len: i32,
        ) -> i32;
        fn cx_generate(
            e: *mut CxEngine,
            prompt: *const c_char,
            prompt_len: i32,
            grammar: *const c_char,
            max_tokens: i32,
            temperature: f32,
            seed: u32,
            f: PieceFn,
            user: *mut c_void,
            n_prompt: *mut i32,
            n_out: *mut i32,
            stop: *mut i32,
        ) -> i32;
    }

    pub struct Llama {
        e: *mut CxEngine,
    }

    impl Drop for Llama {
        fn drop(&mut self) {
            // SAFETY: `e` came from cx_load and is freed once.
            unsafe { cx_free(self.e) };
        }
    }

    impl Llama {
        pub fn load(path: &str, n_ctx: u32, kv_q8: bool, batch: u32) -> Result<Self, String> {
            let p = CString::new(path).map_err(|_| "load_failed".to_string())?;
            let mut err = [0 as c_char; 160];
            // SAFETY: plain C calls with valid pointers; the buffer length is passed.
            let e = unsafe {
                cx_backend_init();
                cx_load(
                    p.as_ptr(),
                    i32::try_from(n_ctx).unwrap_or(8192),
                    i32::try_from(batch.clamp(32, 2048)).unwrap_or(512),
                    999,
                    i32::from(kv_q8),
                    4,
                    err.as_mut_ptr(),
                    160,
                )
            };
            if e.is_null() {
                return Err("load_failed".into());
            }
            Ok(Self { e })
        }
    }

    struct Sink<'a> {
        out: Vec<u8>,
        piece: &'a mut dyn FnMut(&[u8]) -> bool,
    }

    extern "C" fn on_piece(user: *mut c_void, piece: *const c_char, len: i32) -> i32 {
        // SAFETY: `user` is the &mut Sink passed to cx_generate for the time of that call; `piece`
        // points to `len` bytes owned by the shim for the time of this call.
        let sink = unsafe { &mut *user.cast::<Sink<'_>>() };
        let bytes = unsafe {
            std::slice::from_raw_parts(piece.cast::<u8>(), usize::try_from(len).unwrap_or(0))
        };
        sink.out.extend_from_slice(bytes);
        i32::from(!(sink.piece)(bytes))
    }

    impl Engine for Llama {
        fn info(&self) -> Info {
            // SAFETY: `e` is live.
            unsafe {
                Info {
                    n_ctx: u32::try_from(cx_n_ctx(self.e)).unwrap_or(0),
                    model_bytes: cx_model_size(self.e),
                    params: cx_model_params(self.e),
                }
            }
        }

        fn count(&self, text: &str) -> u64 {
            let Ok(len) = i32::try_from(text.len()) else {
                return u64::MAX;
            };
            // SAFETY: the pointer and length describe `text`.
            let n = unsafe { cx_count(self.e, text.as_ptr().cast(), len) };
            u64::try_from(n).unwrap_or(u64::MAX)
        }

        fn template(&self, name: &str, turns: &[Turn]) -> Option<String> {
            let tmpl = CString::new(name).ok()?;
            let roles: Vec<CString> = turns
                .iter()
                .map(|t| CString::new(t.role.as_str()))
                .collect::<Result<_, _>>()
                .ok()?;
            let contents: Vec<CString> = turns
                .iter()
                .map(|t| CString::new(t.content.as_str()))
                .collect::<Result<_, _>>()
                .ok()?;
            let rp: Vec<*const c_char> = roles.iter().map(|c| c.as_ptr()).collect();
            let cp: Vec<*const c_char> = contents.iter().map(|c| c.as_ptr()).collect();
            let n = i32::try_from(turns.len()).ok()?;
            let total: usize = turns.iter().map(|t| t.content.len() + 64).sum::<usize>() * 2 + 256;
            let mut buf = vec![0u8; total];
            loop {
                let cap = i32::try_from(buf.len()).ok()?;
                // SAFETY: arrays of n valid C strings; the buffer and its length.
                let need = unsafe {
                    cx_template(
                        tmpl.as_ptr(),
                        rp.as_ptr(),
                        cp.as_ptr(),
                        n,
                        buf.as_mut_ptr().cast(),
                        cap,
                    )
                };
                if need < 0 {
                    return None;
                }
                let need = usize::try_from(need).ok()?;
                if need <= buf.len() {
                    buf.truncate(need);
                    return String::from_utf8(buf).ok();
                }
                buf.resize(need + 1, 0);
            }
        }

        fn generate(
            &mut self,
            prompt: &str,
            grammar: Option<&str>,
            max_tokens: u32,
            temperature: f64,
            piece: &mut dyn FnMut(&[u8]) -> bool,
        ) -> Result<Generated, String> {
            let g = match grammar {
                Some(g) => Some(CString::new(g).map_err(|_| "bad_grammar".to_string())?),
                None => None,
            };
            let mut sink = Sink {
                out: Vec::new(),
                piece,
            };
            let (mut np, mut no, mut stop) = (0i32, 0i32, 0i32);
            let len = i32::try_from(prompt.len()).map_err(|_| "too_large".to_string())?;
            #[allow(clippy::cast_possible_truncation, reason = "a temperature fits an f32")]
            let temp = temperature as f32;
            // SAFETY: valid pointers for the time of the call; `sink` outlives it.
            let rc = unsafe {
                cx_generate(
                    self.e,
                    prompt.as_ptr().cast(),
                    len,
                    g.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                    i32::try_from(max_tokens).unwrap_or(i32::MAX),
                    temp,
                    42,
                    on_piece,
                    (&raw mut sink).cast(),
                    &raw mut np,
                    &raw mut no,
                    &raw mut stop,
                )
            };
            match rc {
                0 => Ok(Generated {
                    text: String::from_utf8_lossy(&sink.out).into_owned(),
                    tokens_in: u64::try_from(np).unwrap_or(0),
                    tokens_out: u64::try_from(no).unwrap_or(0),
                    max_tokens: stop == 1,
                }),
                -2 => Err("too_large".into()),
                -4 => Err("bad_grammar".into()),
                -1 => Err("bad_request".into()),
                _ => Err("decode_failed".into()),
            }
        }
    }
}
