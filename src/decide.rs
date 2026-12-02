use crate::dict::{normalize, HasWords};
use crate::keymap::{script_of, transpose, Script};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub text: String,
    /// Layout the word was typed in.
    pub typed_in: Script,
    /// Layout to leave active. Same as `typed_in` when only the case changes.
    pub switch_to: Script,
    /// Caps Lock produced this shape (`пРИВЕТ`). The platform releases it.
    pub release_caps: bool,
}

/// Correct `word` when it is not a word in its own script but the same
/// keystrokes are a word in the other one.
///
/// A dictionary word typed as one lowercase letter and then only capitals
/// (`пРИВЕТ`, `hELLO`) is recased to `Привет` / `Hello` and stays on its
/// layout. All capitals and a capital run after the first letter stay.
///
/// `prev` is the word before this one as it stands on screen. A lone letter
/// (`d`) is ambiguous: it is no English word, yet it may be typed on purpose.
/// It is translated only when `prev` is not a word of the script the letter
/// is typed in, so `the` keeps the `d` and a Russian word before it does not.
///
/// Trailing punctuation stays as it appeared on screen (`ghbdtn,` → `привет,`).
/// A punctuation mark that is a letter on the other layout stays inside the
/// word (`cj,frf` → `собака`). Nothing is changed when the typed stem is
/// already a dictionary word, when both interpretations are words, or when
/// neither is.
pub fn autocorrect(word: &str, dict: &impl HasWords, prev: Option<&str>) -> Option<Change> {
    let script = script_of(word)?;
    let chars: Vec<char> = word.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        if chars[end..].iter().any(|ch| ch.is_alphabetic()) {
            break;
        }
        let stem: String = chars[..end].iter().collect();
        if letter_count(&stem) < 1 {
            break;
        }
        if dict.has(script, &normalize(&stem)) {
            return fix_caps_lock(script, &stem, &chars[end..]);
        }
        // Caps Lock and Shift spell abbreviations: `ПШЕ` and `GHBDTN` are
        // not words to translate.
        if stem
            .chars()
            .filter(|ch| ch.is_alphabetic())
            .all(|ch| ch.is_uppercase())
        {
            return None;
        }
        // A lone letter stays when the word before it belongs to this
        // script's dictionary: the text is in this language, so the letter
        // was typed on purpose.
        if letter_count(&stem) == 1
            && prev.is_some_and(|prev| dict.has(script, &normalize(prev)))
        {
            return None;
        }
        if let Some(converted) = other_word(script, &stem, dict) {
            let mut text = drop_stuck_shift(&converted);
            text.extend(chars[end..].iter().copied());
            return Some(Change {
                text,
                typed_in: script,
                switch_to: script.other(),
                release_caps: false,
            });
        }
        if end == 0 {
            break;
        }
        let last = chars[end - 1];
        if last.is_alphabetic() {
            break;
        }
        end -= 1;
    }
    None
}

/// The stem as a word of the other layout, or `None`. An underscore joins
/// the word: `my_var` translates only when every part does, and half of it
/// is never changed.
fn other_word(script: Script, stem: &str, dict: &impl HasWords) -> Option<String> {
    if !stem.contains('_') {
        let converted = transpose(script, stem)?;
        return dict
            .has(script.other(), &normalize(&converted))
            .then_some(converted);
    }
    let mut out = String::with_capacity(stem.len());
    for part in stem.split('_') {
        let converted = transpose(script, part)?;
        if !dict.has(script.other(), &normalize(&converted)) {
            return None;
        }
        if !out.is_empty() {
            out.push('_');
        }
        out.push_str(&converted);
    }
    Some(out)
}

/// Transpose the current word without asking the dictionary.
/// Trailing punctuation stays as it appeared (`ghbdtn,` → `привет,`).
/// A mark inside the word is still a key of the other layout (`cj,frf` → `собака`).
pub fn force_convert(word: &str) -> Option<Change> {
    let script = script_of(word)?;
    let chars: Vec<char> = word.chars().collect();
    let mut end = chars.len();
    while end > 0 && !chars[end - 1].is_alphabetic() {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let stem: String = chars[..end].iter().collect();
    let converted = transpose(script, &stem)?;
    if converted == stem {
        return None;
    }
    let mut text = drop_stuck_shift(&converted);
    text.extend(chars[end..].iter().copied());
    Some(Change {
        text,
        typed_in: script,
        switch_to: script.other(),
        release_caps: false,
    })
}

/// Caps Lock with Shift only on the first letter: `пРИВЕТ` → `Привет`.
/// `None` leaves a dictionary word as it was typed.
fn fix_caps_lock(script: Script, stem: &str, tail: &[char]) -> Option<Change> {
    let fixed = invert_caps_lock(stem)?;
    let mut text = fixed;
    text.extend(tail.iter().copied());
    Some(Change {
        text,
        typed_in: script,
        switch_to: script,
        release_caps: true,
    })
}

fn invert_caps_lock(stem: &str) -> Option<String> {
    let mut chars = stem.chars();
    let first = chars.next()?;
    if !first.is_alphabetic() || !first.is_lowercase() {
        return None;
    }
    let mut out = String::new();
    out.extend(first.to_uppercase());
    let mut rest = false;
    for ch in chars {
        if !ch.is_alphabetic() || !ch.is_uppercase() {
            return None;
        }
        rest = true;
        out.extend(ch.to_lowercase());
    }
    rest.then_some(out)
}

/// Shift held one key too long: `GHjljk;ftv` → `Продолжаем`.
/// All capitals stay capitals. A capital later in the word stays too.
fn drop_stuck_shift(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut letters = chars.iter().enumerate().filter(|(_, ch)| ch.is_alphabetic());
    let Some((_, first)) = letters.next() else {
        return text.to_string();
    };
    let Some((second_at, second)) = letters.next() else {
        return text.to_string();
    };
    if !first.is_uppercase() || !second.is_uppercase() {
        return text.to_string();
    }
    let mut lowered = false;
    for (_, ch) in letters {
        if !ch.is_lowercase() {
            return text.to_string();
        }
        lowered = true;
    }
    if !lowered {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for (index, ch) in chars.into_iter().enumerate() {
        if index == second_at {
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn letter_count(word: &str) -> usize {
    word.chars().filter(|ch| ch.is_alphabetic()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::MapDict;

    fn dict() -> MapDict {
        MapDict::new(
            &["hello", "world", "on", "dog", "the", "cat"],
            &[
                "привет",
                "собака",
                "хорошо",
                "еще",
                "он",
                "не",
                "что",
                "сфе",
            ],
        )
    }

    #[test]
    fn switches_wrong_layout_words() {
        let dict = dict();
        assert_eq!(autocorrect("ghbdtn", &dict, None).unwrap().text, "привет");
        assert_eq!(autocorrect("Ghbdtn", &dict, None).unwrap().text, "Привет");
        assert_eq!(autocorrect("cj,frf", &dict, None).unwrap().text, "собака");
        assert_eq!(autocorrect("[jhjij", &dict, None).unwrap().text, "хорошо");
        assert_eq!(autocorrect("руддщ", &dict, None).unwrap().text, "hello");
        assert_eq!(autocorrect("jy", &dict, None).unwrap().text, "он");
        assert_eq!(autocorrect("xnj", &dict, None).unwrap().text, "что");
    }

    #[test]
    fn stuck_shift_on_the_second_letter_becomes_one_capital() {
        let dict = MapDict::new(&[], &["продолжаем", "привет", "собака"]);
        assert_eq!(autocorrect("GHjljk;ftv", &dict, None).unwrap().text, "Продолжаем");
        assert_eq!(autocorrect("GHbdtn", &dict, None).unwrap().text, "Привет");
        assert_eq!(autocorrect("CJ,frf", &dict, None).unwrap().text, "Собака");
        assert!(autocorrect("GHBDTN", &dict, None).is_none());
        assert_eq!(autocorrect("GhBdtn", &dict, None).unwrap().text, "ПрИвет");
        assert_eq!(force_convert("GHjljk;ftv").unwrap().text, "Продолжаем");
    }

    #[test]
    fn keeps_real_words_and_unknowns() {
        let dict = dict();
        assert!(autocorrect("hello", &dict, None).is_none());
        assert!(autocorrect("привет", &dict, None).is_none());
        assert!(autocorrect("on", &dict, None).is_none());
        assert!(autocorrect("asdf", &dict, None).is_none());
        assert!(autocorrect("q", &dict, None).is_none());
        assert!(autocorrect("cat", &dict, None).is_none());
        assert!(autocorrect("сфе", &dict, None).is_none());
    }

    #[test]
    fn lone_letter_uses_the_word_before() {
        let dict = MapDict::new(&["hello", "the"], &["в", "привет"]);
        assert_eq!(autocorrect("d", &dict, None).unwrap().text, "в");
        assert_eq!(autocorrect("d,", &dict, None).unwrap().text, "в,");
        assert_eq!(autocorrect("d", &dict, Some("привет")).unwrap().text, "в");
        assert!(autocorrect("d", &dict, Some("the")).is_none());
        assert!(autocorrect("d", &dict, Some("asdf")).is_some());
        assert!(autocorrect("в", &dict, None).is_none());
        assert_eq!(
            autocorrect("ghbdtn", &dict, Some("the")).unwrap().text,
            "привет"
        );
    }

    #[test]
    fn underscored_word_is_one_word() {
        let dict = MapDict::new(&["my", "var"], &[]);
        assert_eq!(autocorrect("ьн_мфк", &dict, None).unwrap().text, "my_var");
        assert!(autocorrect("ьн_хзх", &dict, None).is_none());
        assert!(autocorrect("_ьн", &dict, None).is_none());
        assert_eq!(force_convert("ьн_мфк").unwrap().text, "my_var");
    }

    #[test]
    fn peels_trailing_punctuation() {
        let dict = dict();
        assert_eq!(autocorrect("ghbdtn,", &dict, None).unwrap().text, "привет,");
        assert_eq!(autocorrect("ghbdtn.", &dict, None).unwrap().text, "привет.");
        assert!(autocorrect("hello,", &dict, None).is_none());
    }

    #[test]
    fn caps_lock_on_the_first_letter_flips_case() {
        let dict = dict();
        let ru = autocorrect("пРИВЕТ", &dict, None).unwrap();
        assert_eq!(ru.text, "Привет");
        assert_eq!(ru.typed_in, Script::Ru);
        assert_eq!(ru.switch_to, Script::Ru);
        assert!(ru.release_caps);
        assert!(!autocorrect("ghbdtn", &dict, None).unwrap().release_caps);
        assert_eq!(autocorrect("пРИВЕТ,", &dict, None).unwrap().text, "Привет,");

        let en = autocorrect("hELLO", &dict, None).unwrap();
        assert_eq!(en.text, "Hello");
        assert_eq!(en.typed_in, Script::En);
        assert_eq!(en.switch_to, Script::En);
        assert_eq!(autocorrect("hELLO,", &dict, None).unwrap().text, "Hello,");

        let yo = MapDict::new(&[], &["ежик"]);
        assert_eq!(autocorrect("ёЖИК", &yo, None).unwrap().text, "Ёжик");
        let short = MapDict::new(&[], &["на"]);
        assert_eq!(autocorrect("нА", &short, None).unwrap().text, "На");
        let abbr = MapDict::new(&["ios"], &["сша"]);
        assert_eq!(autocorrect("iOS", &abbr, None).unwrap().text, "Ios");
        assert_eq!(autocorrect("сША", &abbr, None).unwrap().text, "Сша");
    }

    #[test]
    fn other_case_patterns_stay() {
        let dict = dict();
        assert!(autocorrect("ПРИВЕТ", &dict, None).is_none());
        assert!(autocorrect("ПРивет", &dict, None).is_none());
        assert!(autocorrect("пРивет", &dict, None).is_none());
        assert!(autocorrect("Привет", &dict, None).is_none());
        assert!(autocorrect("привет", &dict, None).is_none());
        assert!(autocorrect("HELLO", &dict, None).is_none());
        assert!(autocorrect("HEllo", &dict, None).is_none());
        assert!(autocorrect("Hello", &dict, None).is_none());
        let unknown = MapDict::new(&[], &[]);
        assert!(autocorrect("пРИВЕТ", &unknown, None).is_none());
    }

    #[test]
    fn all_capitals_stay_as_abbreviations() {
        let dict = MapDict::new(&["git"], &["привет"]);
        assert!(autocorrect("ПШЕ", &dict, None).is_none());
        assert!(autocorrect("GHBDTN", &dict, None).is_none());
        assert!(autocorrect("D", &dict, None).is_none());
        assert_eq!(autocorrect("Ghbdtn", &dict, None).unwrap().text, "Привет");
        assert_eq!(force_convert("GHBDTN").unwrap().text, "ПРИВЕТ");
    }

    #[test]
    fn yo_matches_dictionary_without_yo() {
        let dict = dict();
        assert!(autocorrect("ещё", &dict, None).is_none());
    }

    #[test]
    fn force_ignores_dictionary() {
        assert_eq!(force_convert("asdf").unwrap().text, "фыва");
        assert_eq!(force_convert("ghbdtn,").unwrap().text, "привет,");
        assert_eq!(force_convert("cj,frf").unwrap().text, "собака");
    }

    #[test]
    fn embedded_dictionary_handles_everyday_words() {
        use crate::dict::StaticDict;
        let dict = StaticDict::load();
        assert!(dict.has(Script::Ru, "привет"));
        assert!(dict.has(Script::En, "hello"));
        assert_eq!(autocorrect("ghbdtn", &dict, None).unwrap().text, "привет");
        assert_eq!(autocorrect("cj,frf", &dict, None).unwrap().text, "собака");
        assert_eq!(autocorrect("[jhjij", &dict, None).unwrap().text, "хорошо");
        assert_eq!(autocorrect("руддщ", &dict, None).unwrap().text, "hello");
        assert!(autocorrect("hello", &dict, None).is_none());
        assert!(autocorrect("привет", &dict, None).is_none());
        assert_eq!(autocorrect("пРИВЕТ", &dict, None).unwrap().text, "Привет");
        assert_eq!(autocorrect("hELLO", &dict, None).unwrap().text, "Hello");
        assert!(autocorrect("ПРИВЕТ", &dict, None).is_none());
        assert!(autocorrect("ПРивет", &dict, None).is_none());
        assert!(autocorrect("the", &dict, None).is_none());
        assert!(autocorrect("собака", &dict, None).is_none());
        assert_eq!(autocorrect("пше", &dict, None).unwrap().text, "git");
        assert_eq!(autocorrect("вшаа", &dict, None).unwrap().text, "diff");
        assert_eq!(autocorrect("кь", &dict, None).unwrap().text, "rm");
        assert_eq!(autocorrect("згдд", &dict, None).unwrap().text, "pull");
        assert_eq!(autocorrect("св", &dict, None).unwrap().text, "cd");
        assert!(!dict.has(Script::Ru, "пше"));
        assert!(dict.has(Script::En, "..."));
        let dots = autocorrect("ююю", &dict, None).unwrap();
        assert_eq!(dots.text, "...");
        assert_eq!(dots.switch_to, Script::En);
        assert!(autocorrect("ЮЮЮ", &dict, None).is_none());
        assert!(autocorrect("юю", &dict, None).is_none());
        for word in [
            "code", "file", "data", "true", "false", "name", "test", "main",
        ] {
            assert!(
                autocorrect(word, &dict, None).is_none(),
                "{word} should stay as typed"
            );
        }
    }
}
