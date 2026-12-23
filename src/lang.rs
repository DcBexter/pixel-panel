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
    text.lines().filter(|l| !l.starts_with("# ")).filter_map(|l| l.split_once('=')).filter(|(_, t)| !t.is_empty())
}

/// The languages to choose from: code and name.
pub fn available() -> Vec<(String, String)> {
    let mut list: Vec<_> = BUILT_IN.iter().map(|(c, n, _)| (c.to_string(), n.to_string())).collect();
    for dir in crate::conf::data_dirs("Languages") {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let Some(code) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            if p.extension().is_some_and(|x| x == "txt") && !list.iter().any(|(c, _)| c == code) {
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                let name = text.lines().find_map(|l| l.strip_prefix("#name=")).unwrap_or(code).to_string();
                list.push((code.to_string(), name));
            }
        }
    }
    list
}

/// The system's language when it is there, otherwise English.
pub fn system_language() -> String {
    let code = system_locale().get(..2).unwrap_or("en").to_lowercase();
    if BUILT_IN.iter().any(|(c, ..)| *c == code) { code } else { "en".into() }
}

#[cfg(windows)]
fn system_locale() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut b = [0u16; 85];
    // the language Windows is shown in; the format of dates and numbers can be that of another country
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, b.as_mut_ptr(), b.len() as i32, 0) };
    String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize])
}

#[cfg(not(windows))]
fn system_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

pub fn set_language(code: &str) {
    let built_in = BUILT_IN.iter().find(|(c, ..)| *c == code).map_or("", |(_, _, t)| t);
    let mut texts: Texts = parse(built_in).collect();
    for dir in crate::conf::data_dirs("Languages") {
        if let Ok(t) = std::fs::read_to_string(dir.join(format!("{code}.txt"))) {
            // kept until the end; it is one small file for each change of language
            texts.extend(parse(t.leak()));
        }
    }
    *TEXTS.write().unwrap() = Some(texts);
}

/// The text in the chosen language.
pub fn tr(en: &'static str) -> &'static str {
    TEXTS.read().unwrap().as_ref().and_then(|t| t.get(en).copied()).unwrap_or(en)
}

/// The same for a text that only comes while the program runs, such as the name of an effect from a plugin.
pub fn tr_any(en: &str) -> String {
    TEXTS.read().unwrap().as_ref().and_then(|t| t.get(en).copied()).unwrap_or(en).to_string()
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
pub fn tf(en: &'static str, with: &[&dyn std::fmt::Display]) -> String {
    let mut parts = tr(en).split("{}");
    let mut s = parts.next().unwrap_or_default().to_string();
    for (i, p) in parts.enumerate() {
        if let Some(w) = with.get(i) {
            s += &w.to_string();
        }
        s += p;
    }
    s
}

/// Marks a text in a table for translation; it goes through `tr` where it is shown.
pub const fn mark(en: &'static str) -> &'static str {
    en
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Every text given to `tr`, `tf` and `mark` in the source.
    fn keys() -> Vec<String> {
        let mut keys = Vec::new();
        for e in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let s = std::fs::read_to_string(e.unwrap().path()).unwrap();
            let code = s.split("#[cfg(test)]").next().unwrap();
            for call in ["tr(", "tf(", "mark("] {
                for (at, _) in code.match_indices(call) {
                    let before = code[..at].chars().next_back().unwrap_or(' ');
                    let rest = code[at + call.len()..].trim_start();
                    if before.is_alphanumeric() || before == '_' || !rest.starts_with('"') {
                        continue;
                    }
                    let end = rest[1..].find('"').unwrap() + 1;
                    keys.push(rest[1..end].to_string());
                }
            }
        }
        keys.sort_by_key(|k| k.to_lowercase());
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
        for (code, _, text) in BUILT_IN.iter().filter(|l| l.0 != "en") {
            let t: Texts = parse(text).collect();
            for k in &keys {
                match t.get(k.as_str()) {
                    None => bad.push(format!("{code}: missing {k}")),
                    Some(v) if v.matches("{}").count() != k.matches("{}").count() => {
                        bad.push(format!("{code}: {{}} in {k}"))
                    }
                    _ => {}
                }
            }
            bad.extend(t.keys().filter(|k| !keys.iter().any(|x| x == *k)).map(|k| format!("{code}: unused {k}")));
        }
        assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
    }
}
