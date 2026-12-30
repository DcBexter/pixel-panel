//! Languages. The English text is the key; `lang/xx.txt` holds one `English=Translation` per line. All of them are
//! in the program. A file with the same form in the `Languages` folder adds a language or changes texts.
use std::collections::HashMap;
use std::sync::RwLock;

/// code, name in the language itself, texts
pub const BUILT_IN: &[(&str, &str, &str)] = &[
    ("cs", "Čeština", include_str!("../lang/cs.txt")),
    ("de", "Deutsch", include_str!("../lang/de.txt")),
    ("en", "English", ""),
    ("es", "Español", include_str!("../lang/es.txt")),
    ("fr", "Français", include_str!("../lang/fr.txt")),
    ("it", "Italiano", include_str!("../lang/it.txt")),
    ("nl", "Nederlands", include_str!("../lang/nl.txt")),
    ("pl", "Polski", include_str!("../lang/pl.txt")),
    ("pt", "Português", include_str!("../lang/pt.txt")),
    ("ru", "Русский", include_str!("../lang/ru.txt")),
    ("tr", "Türkçe", include_str!("../lang/tr.txt")),
    ("uk", "Українська", include_str!("../lang/uk.txt")),
];

type Texts = HashMap<&'static str, &'static str>;
static TEXTS: RwLock<Option<Texts>> = RwLock::new(None);

fn parse(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    text.lines()
        .filter(|line| !line.starts_with("# "))
        .filter_map(|line| line.split_once('='))
        .filter(|(_, translation)| !translation.is_empty())
}

/// The languages to choose from: code and name.
pub fn available() -> Vec<(String, String)> {
    let mut list: Vec<_> = BUILT_IN.iter().map(|(code, name, _)| (code.to_string(), name.to_string())).collect();
    for folder in crate::conf::data_dirs("Languages") {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(code) = path.file_stem().and_then(|stem| stem.to_str()) else { continue };
            if path.extension().is_some_and(|extension| extension == "txt")
                && !list.iter().any(|(listed, _)| listed == code)
            {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let name = text.lines().find_map(|line| line.strip_prefix("#name=")).unwrap_or(code).to_string();
                list.push((code.to_string(), name));
            }
        }
    }
    list
}

/// The system's language when it is there, otherwise English.
pub fn system_language() -> String {
    let code = system_locale().get(..2).unwrap_or("en").to_lowercase();
    if BUILT_IN.iter().any(|(known, ..)| *known == code) { code } else { "en".into() }
}

#[cfg(windows)]
fn system_locale() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut buffer = [0u16; 85];
    // the language Windows is shown in; the format of dates and numbers can be that of another country
    // SAFETY: the call is told how much room there is
    let length =
        unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buffer.as_mut_ptr(), buffer.len() as i32, 0) };
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

#[cfg(not(windows))]
fn system_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default()
}

pub fn set_language(code: &str) {
    let built_in = BUILT_IN.iter().find(|(known, ..)| *known == code).map_or("", |(_, _, text)| text);
    let mut texts: Texts = parse(built_in).collect();
    for folder in crate::conf::data_dirs("Languages") {
        if let Ok(file_text) = std::fs::read_to_string(folder.join(format!("{code}.txt"))) {
            // kept until the end; it is one small file for each change of language
            texts.extend(parse(file_text.leak()));
        }
    }
    *TEXTS.write().unwrap() = Some(texts);
}

/// The text in the chosen language.
pub fn tr(english: &'static str) -> &'static str {
    TEXTS.read().unwrap().as_ref().and_then(|texts| texts.get(english).copied()).unwrap_or(english)
}

/// The same for a text that only comes while the program runs, such as the name of an effect from a plugin.
pub fn tr_any(english: &str) -> String {
    TEXTS.read().unwrap().as_ref().and_then(|texts| texts.get(english).copied()).unwrap_or(english).to_string()
}

/// The texts of the plugins that come with the program.
const _: &[&str] = &[
    mark("More effects"),
    mark("Vignette, film grain, posterize and solarize"),
    mark("Vignette"),
    mark("Film grain"),
    mark("Posterize"),
    mark("Solarize"),
    mark("Opens SVG drawings (resvg)"),
];

/// The same with `{}` filled in, one after the other.
pub fn tf(english: &'static str, with: &[&dyn std::fmt::Display]) -> String {
    let mut parts = tr(english).split("{}");
    let mut result = parts.next().unwrap_or_default().to_string();
    for (index, part) in parts.enumerate() {
        if let Some(value) = with.get(index) {
            result += &value.to_string();
        }
        result += part;
    }
    result
}

/// Marks a text in a table for translation; it goes through `tr` where it is shown.
pub const fn mark(english: &'static str) -> &'static str {
    english
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Every text given to `tr`, `tf` and `mark` in the source, and those of the windows for updates.
    fn keys() -> Vec<String> {
        let mut keys = Vec::new();
        for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let source = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let code = source.split("#[cfg(test)]").next().unwrap();
            for call in ["tr(", "tf(", "mark("] {
                for (position, _) in code.match_indices(call) {
                    let before = code[..position].chars().next_back().unwrap_or(' ');
                    let rest = code[position + call.len()..].trim_start();
                    if before.is_alphanumeric() || before == '_' || !rest.starts_with('"') {
                        continue;
                    }
                    let end = rest[1..].find('"').unwrap() + 1;
                    keys.push(rest[1..end].to_string());
                }
            }
        }
        keys.extend(rust_bausteine::update::TEXTS.iter().map(|(english, _)| english.to_string()));
        keys.sort_by_key(|key| key.to_lowercase());
        keys.dedup();
        keys
    }

    /// `cargo test` writes the list of texts to target/keys.txt for translators.
    #[test]
    fn every_language_is_complete() {
        let keys = keys();
        assert!(keys.len() > 200);
        // this test runs from target/debug/deps
        let exe = std::env::current_exe().unwrap();
        std::fs::write(exe.ancestors().nth(3).unwrap().join("keys.txt"), keys.join("\n")).unwrap();
        let mut bad = Vec::new();
        for (code, _, text) in BUILT_IN.iter().filter(|entry| entry.0 != "en") {
            let translations: Texts = parse(text).collect();
            for key in &keys {
                match translations.get(key.as_str()) {
                    None => bad.push(format!("{code}: missing {key}")),
                    Some(value) if value.matches("{}").count() != key.matches("{}").count() => {
                        bad.push(format!("{code}: {{}} in {key}"))
                    }
                    _ => {}
                }
            }
            bad.extend(
                translations
                    .keys()
                    .filter(|key| !keys.iter().any(|known| known == *key))
                    .map(|key| format!("{code}: unused {key}")),
            );
        }
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
    }
}
