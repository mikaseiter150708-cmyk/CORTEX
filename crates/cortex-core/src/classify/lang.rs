//! Language of a record for the No-AI way of step 5.1 (05 §4.1 `lang`): the simplest thing that gives an
//! ISO 639-1 code — counting function words. German, Swiss German (`de-CH`), English, French, Italian
//! and Spanish are told apart; a text without a known function word has no language of its own and
//! takes the one of its conversation.

use std::collections::HashSet;
use std::sync::LazyLock;

const DE: &str = "der die das und ist nicht ich du wir sie ein eine einen einem mit für auf auch aber \
    oder wenn dann noch schon nur wie was warum bitte nein ja kann kannst soll muss wird werden habe \
    hast hat sind bin mach mache nimm gibt mir dir mich dich den dem des zu zum zur im von bei aus \
    nach über unter kein keine sehr mehr hier jetzt immer nie wieder danke gut so dass weil es er \
    haben sein diese dieser dieses";
const CH: &str = "isch nöd nid gseit gsi hesch hani hets öppis öpper chli gäll chasch chunnt \
    mues wänn üs üsi nüt ned wott luege mached goht gaht gits mömmer simmer häsch dänn eifach \
    villicht uf biispiel merci hoi sali nüme scho guet";
const EN: &str = "the and is are was were not you your we they this that these those with for from \
    have has had will would can could should what why how when where which who please yes no it its \
    of to in on at by an be been do does did but or if then there here just only also very more now \
    always never again thanks good about into out up my me our their them he she his her as so";
const FR: &str =
    "le la les un une des et est ne pas je tu nous vous ils elles avec pour dans sur que \
    qui quoi comment pourquoi quand où mais ou donc merci oui non très plus ce cette ces du au aux \
    être avoir fait faire";
const IT: &str = "il lo gli un una e è non io tu noi voi loro con per che chi come perché quando dove \
    ma anche grazie sì molto più questo questa questi del della dei delle al alla sono essere avere \
    fare";
const ES: &str = "el los las un una y es no yo tú nosotros con para que quien cómo por qué cuando \
    donde pero también gracias sí muy más este esta estos del al son ser estar tener hacer hay";

fn set(words: &'static str) -> HashSet<&'static str> {
    words.split_whitespace().collect()
}

static LISTS: LazyLock<[(&'static str, HashSet<&'static str>); 6]> = LazyLock::new(|| {
    [
        ("de", set(DE)),
        ("de-CH", set(CH)),
        ("en", set(EN)),
        ("fr", set(FR)),
        ("it", set(IT)),
        ("es", set(ES)),
    ]
});

/// Words looked at; the language of a long text shows in its beginning.
const MAX_WORDS: usize = 400;

/// The main language of a text, or `None` when no function word of a known language occurs.
#[must_use]
pub fn detect(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    let mut hits = [0usize; 6];
    for word in lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(MAX_WORDS)
    {
        for (i, (_, list)) in LISTS.iter().enumerate() {
            if list.contains(word) {
                hits[i] += 1;
            }
        }
    }
    let (de, ch) = (hits[0], hits[1]);
    // Swiss German is German with its own words: both lists count for the family
    let german = de + ch;
    let others = [
        ("en", hits[2]),
        ("fr", hits[3]),
        ("it", hits[4]),
        ("es", hits[5]),
    ];
    let best_other = others
        .iter()
        .copied()
        .max_by_key(|o| o.1)
        .unwrap_or(("en", 0));
    if german == 0 && best_other.1 == 0 {
        return None;
    }
    if german > best_other.1 || (german == best_other.1 && lower.contains(['ä', 'ö', 'ü', 'ß']))
    {
        // dialect words carry it: two of them, or one next to at most as much standard German
        return Some(if ch >= 2 || (ch == 1 && de <= 1) {
            "de-CH"
        } else {
            "de"
        });
    }
    if german == best_other.1 {
        return None;
    }
    // equal counts among the others: the first of en, fr, it, es
    others.iter().find(|o| o.1 == best_other.1).map(|o| o.0)
}

#[cfg(test)]
mod tests {
    use super::detect;

    #[test]
    fn german_english_and_swiss_german() {
        assert_eq!(
            detect("nimm tauri, nicht electron. electron ist zu fett"),
            Some("de")
        );
        assert_eq!(
            detect("Please use pnpm for this repo, not npm."),
            Some("en")
        );
        assert_eq!(
            detect("das isch falsch, ich ha gseit nöd so"),
            Some("de-CH")
        );
        assert_eq!(detect("hesch öppis gfunde?"), Some("de-CH"));
        assert_eq!(
            detect("Wir sind im September nach Winterthur gezogen."),
            Some("de")
        );
    }

    #[test]
    fn other_languages_and_texts_without_a_function_word() {
        assert_eq!(detect("Merci, c'est très bien pour nous."), Some("fr"));
        assert_eq!(detect("Grazie, questo è molto più chiaro."), Some("it"));
        assert_eq!(
            detect("Gracias, esto es muy claro para nosotros."),
            Some("es")
        );
        assert_eq!(detect("blender -b scene.blend -f 1"), None);
        assert_eq!(detect("42"), None);
        assert_eq!(detect(""), None);
    }

    #[test]
    fn codes_fit_the_pattern_of_the_schema() {
        let re = regex::Regex::new("^[a-z]{2}(-[A-Z]{2})?$").unwrap();
        for text in ["ja genau", "yes please", "das isch guet, gäll", "oui merci"] {
            let code = detect(text).unwrap();
            assert!(re.is_match(code), "{code}");
        }
    }
}
