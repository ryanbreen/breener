//! Large and small letters where a language or the place in a word has a say (CSS Text 3, section 2.1, and
//! chapter 3.13 of the Unicode standard).

use breener_css::style::TextTransform;

/// The text changed as a whole, where one letter after the other would not do. None if that is good enough.
pub fn change(text: &str, how: TextTransform, lang: &str) -> Option<String> {
    let turkic = matches!(lang, "tr" | "az");
    match how {
        // At the end of a word the small sigma looks different.
        TextTransform::Lowercase if turkic => Some(text.replace("I\u{307}", "i").replace('I', "\u{131}").replace('\u{130}', "i").to_lowercase()),
        TextTransform::Lowercase if text.contains('\u{3a3}') => Some(text.to_lowercase()),
        TextTransform::Uppercase if turkic => Some(text.replace('i', "\u{130}").to_uppercase()),
        TextTransform::Uppercase if lang == "el" => Some(greek(text)),
        TextTransform::Capitalize if turkic || lang == "nl" => {
            let mut out = String::with_capacity(text.len() + 4);
            let mut inside = false;
            let mut all = text.chars().peekable();
            while let Some(c) = all.next() {
                let starts = !inside && breener_text::is_word(c);
                inside = breener_text::is_word(c) || inside && (matches!(c, '\'' | '\u{2019}') || breener_text::is_mark(c));
                match c {
                    'i' if starts && turkic => out.push('\u{130}'),
                    'i' if starts && all.next_if_eq(&'j').is_some() => out.push_str("IJ"),
                    _ if starts => out.extend(title(c)),
                    _ => out.push(c),
                }
            }
            Some(out)
        }
        _ => None,
    }
}

/// A letter at the start of a word. Where one sign stands for two letters only the first of them is large.
pub fn title(c: char) -> impl Iterator<Item = char> {
    let one = match c as u32 {
        n @ 0x1c4..=0x1cc => Some(0x1c5 + (n - 0x1c4) / 3 * 3),
        0x1f1..=0x1f3 => Some(0x1f2),
        n @ 0x1f80..=0x1faf => Some(n | 8),
        0x1fb3 => Some(0x1fbc),
        0x1fc3 => Some(0x1fcc),
        0x1ff3 => Some(0x1ffc),
        _ => None,
    }.and_then(char::from_u32);
    let mut large = c.to_uppercase();
    let first = one.or_else(|| large.next());
    // A letter that becomes two, such as the German one, has a small second one.
    first.into_iter().chain(large.filter(move |_| one.is_none()).flat_map(char::to_lowercase))
}

/// Greek in large letters has no accents. Two vowels that an accent kept apart get two dots for that.
fn greek(text: &str) -> String {
    let plain = |c: char| Some(match c {
        'ά' | 'Ά' => 'Α',
        'έ' | 'Έ' => 'Ε',
        'ή' | 'Ή' => 'Η',
        'ί' | 'Ί' => 'Ι',
        'ό' | 'Ό' => 'Ο',
        'ύ' | 'Ύ' => 'Υ',
        'ώ' | 'Ώ' => 'Ω',
        'ΐ' => 'Ϊ',
        'ΰ' => 'Ϋ',
        _ => return None,
    });
    let all: Vec<char> = text.chars().collect();
    let letter = |n: Option<usize>| n.and_then(|n| all.get(n)).is_some_and(|c| c.is_alphabetic());
    let mut out = String::with_capacity(text.len());
    let mut apart = false;
    for (n, &c) in all.iter().enumerate() {
        // The word "or" keeps its accent.
        let alone = matches!(c, 'ή' | 'Ή') && !letter(n.checked_sub(1)) && !letter(Some(n + 1));
        match (plain(c), c) {
            _ if alone => out.push('Ή'),
            (Some(c), _) => out.push(c),
            (None, 'ι') if apart => out.push('Ϊ'),
            (None, 'υ') if apart => out.push('Ϋ'),
            _ => out.extend(c.to_uppercase()),
        }
        apart = matches!(c, 'ά' | 'έ' | 'ό' | 'ή' | 'Ά' | 'Έ' | 'Ό' | 'Ή') && !alone;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_their_own_letters() {
        let up = |t, l| change(t, TextTransform::Uppercase, l);
        assert_eq!(up("ευφυΐα Νεράιδα ή εγώ", "el").as_deref(), Some("ΕΥΦΥΪΑ ΝΕΡΑΪΔΑ Ή ΕΓΩ"));
        assert_eq!(up("iki ışık", "tr").as_deref(), Some("İKİ IŞIK"));
        assert_eq!(change("ijsland is groot", TextTransform::Capitalize, "nl").as_deref(), Some("IJsland Is Groot"));
        assert_eq!(change("ΟΔΟΣ", TextTransform::Lowercase, "").as_deref(), Some("οδος".replace('σ', "ς").as_str()));
        assert_eq!(up("plain", "en"), None);
    }
}
