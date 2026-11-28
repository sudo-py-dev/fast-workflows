//! Translations for text produced in Rust.
//!
//! Slint translates `@tr` strings in the `.slint` files from the catalogs under
//! `translations/`, which `build.rs` compiles into the binary. Rust messages use the same
//! catalogs through [`tr!`] and [`trn!`], so each language lives in one `.po` file.
//! English is the source language and needs no catalog.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::RwLock;

const CATALOGS: &[(&str, &str)] = &[(
    "he",
    include_str!("../translations/he/LC_MESSAGES/fast-workflows.po"),
)];
const RIGHT_TO_LEFT: &[&str] = &["ar", "fa", "he", "ur", "yi"];

/// Languages offered in settings, as (code, name in that language).
pub const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("he", "עברית")];

static ACTIVE: RwLock<Option<Catalog>> = RwLock::new(None);

struct Catalog {
    language: &'static str,
    /// Message ID, or `singular\u{4}plural` for plural messages, to its translated forms.
    messages: HashMap<String, Vec<String>>,
}

/// The language to show: `FAST_WORKFLOWS_LANG` if set, else the saved preference, else the
/// system locale, else English.
pub fn requested_language(preference: &str) -> String {
    std::env::var("FAST_WORKFLOWS_LANG")
        .ok()
        .filter(|language| !language.trim().is_empty())
        .or_else(|| (!preference.is_empty()).then(|| preference.to_owned()))
        .or_else(sys_locale::get_locale)
        .unwrap_or_else(|| "en".into())
}

fn base(language: &str) -> &str {
    language
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or(language)
}

/// Activates the catalog for `language` and returns its code, or `None` for English.
pub fn select(language: &str) -> Option<&'static str> {
    let normalized = language.replace('_', "-");
    let found = CATALOGS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&normalized))
        .or_else(|| {
            CATALOGS
                .iter()
                .find(|(name, _)| base(name).eq_ignore_ascii_case(base(&normalized)))
        });
    let mut active = ACTIVE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match found {
        Some((name, _))
            if active
                .as_ref()
                .is_some_and(|catalog| catalog.language == *name) => {}
        Some((name, text)) => {
            *active = Some(Catalog {
                language: name,
                messages: parse(text),
            });
        }
        None => *active = None,
    }
    found.map(|(name, _)| *name)
}

fn with_catalog<T>(read: impl FnOnce(&Catalog) -> Option<T>) -> Option<T> {
    ACTIVE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(read)
}

pub fn is_right_to_left(language: &str) -> bool {
    RIGHT_TO_LEFT.contains(&base(language).to_ascii_lowercase().as_str())
}

pub fn translate(message: &str) -> String {
    with_catalog(|catalog| {
        catalog
            .messages
            .get(message)
            .and_then(|forms| forms.first())
            .filter(|text| !text.is_empty())
            .cloned()
    })
    .unwrap_or_else(|| message.to_owned())
}

pub fn translate_plural(one: &str, other: &str, count: i64) -> String {
    // English and Hebrew both use the gettext rule `plural=(n != 1)`.
    let index = usize::from(count != 1);
    with_catalog(|catalog| {
        catalog
            .messages
            .get(&format!("{one}\u{4}{other}"))
            .and_then(|forms| forms.get(index))
            .filter(|text| !text.is_empty())
            .cloned()
    })
    .unwrap_or_else(|| if index == 0 { one } else { other }.to_owned())
}

/// Replaces `{0}`, `{1}`, … with the arguments.
pub fn format(template: &str, args: &[&dyn Display]) -> String {
    let mut text = template.to_owned();
    for (index, arg) in args.iter().enumerate() {
        text = text.replace(&format!("{{{index}}}"), &arg.to_string());
    }
    text
}

/// Translates a message and fills `{0}`, `{1}`, … placeholders.
macro_rules! tr {
    ($message:literal $(, $arg:expr)* $(,)?) => {
        $crate::i18n::format(&$crate::i18n::translate($message), &[$(&$arg),*])
    };
}

/// Translates a message with a singular and plural form. `{n}` is the count.
macro_rules! trn {
    ($one:literal, $other:literal, $count:expr $(, $arg:expr)* $(,)?) => {{
        let count = $count;
        $crate::i18n::format(
            &$crate::i18n::translate_plural($one, $other, count as i64)
                .replace("{n}", &count.to_string()),
            &[$(&$arg),*],
        )
    }};
}

pub(crate) use {tr, trn};

/// Describes when a workspace was last opened, in the user's time zone and language.
pub fn last_opened(at: Option<&str>) -> String {
    use chrono::{DateTime, Local};
    let Some(at) = at.and_then(|at| DateTime::parse_from_rfc3339(at).ok()) else {
        return tr!("Never opened");
    };
    let at = at.with_timezone(&Local);
    let locale =
        with_catalog(|catalog| chrono_locale(catalog.language)).unwrap_or(chrono::Locale::en_US);
    let time = at.format_localized("%H:%M", locale);
    let days = (Local::now().date_naive() - at.date_naive()).num_days();
    match days {
        0 => tr!("Opened today at {0}", time),
        1 => tr!("Opened yesterday at {0}", time),
        _ => tr!("Opened {0}", at.format_localized("%-d %b %Y", locale)),
    }
}

fn chrono_locale(language: &str) -> Option<chrono::Locale> {
    let posix = match base(language) {
        "he" => "he_IL",
        "ar" => "ar_SA",
        _ => return chrono::Locale::try_from(language.replace('-', "_").as_str()).ok(),
    };
    chrono::Locale::try_from(posix).ok()
}

/// Parses the message entries of a gettext `.po` file.
fn parse(text: &str) -> HashMap<String, Vec<String>> {
    #[derive(Default)]
    struct Entry {
        id: String,
        plural: Option<String>,
        forms: Vec<String>,
    }
    fn unquote(value: &str) -> String {
        let value = value.trim();
        let inner = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(value);
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(char) = chars.next() {
            if char == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => {}
                }
            } else {
                out.push(char);
            }
        }
        out
    }
    fn finish(entry: Entry, messages: &mut HashMap<String, Vec<String>>) {
        if entry.id.is_empty() || entry.forms.iter().all(String::is_empty) {
            return;
        }
        let key = match entry.plural {
            Some(plural) => format!("{}\u{4}{plural}", entry.id),
            None => entry.id,
        };
        messages.entry(key).or_insert(entry.forms);
    }

    let mut messages = HashMap::new();
    let mut entry = Entry::default();
    // Which string a continuation line extends: 0 id, 1 plural, 2+ a translated form.
    let mut target = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            finish(std::mem::take(&mut entry), &mut messages);
            let _ = unquote(rest);
            target = None;
        } else if let Some(rest) = line.strip_prefix("msgid_plural ") {
            entry.plural = Some(unquote(rest));
            target = Some(1);
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            if !entry.forms.is_empty() {
                finish(std::mem::take(&mut entry), &mut messages);
            }
            entry.id = unquote(rest);
            target = Some(0);
        } else if let Some(rest) = line.strip_prefix("msgstr[") {
            let (index, value) = rest.split_once(']').unwrap_or(("0", rest));
            let index: usize = index.parse().unwrap_or(0);
            if entry.forms.len() <= index {
                entry.forms.resize(index + 1, String::new());
            }
            entry.forms[index] = unquote(value);
            target = Some(2 + index);
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            entry.forms = vec![unquote(rest)];
            target = Some(2);
        } else if line.starts_with('"') {
            let value = unquote(line);
            match target {
                Some(0) => entry.id.push_str(&value),
                Some(1) => {
                    if let Some(plural) = &mut entry.plural {
                        plural.push_str(&value);
                    }
                }
                Some(index) => {
                    if let Some(form) = entry.forms.get_mut(index - 2) {
                        form.push_str(&value);
                    }
                }
                None => {}
            }
        }
    }
    finish(entry, &mut messages);
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_po_entries_and_fills_placeholders() {
        let messages = parse(
            r#"
msgid ""
msgstr "Content-Type: text/plain; charset=UTF-8\n"

msgctxt "Rust"
msgid "Sent {0} of {1}"
msgstr "נשלחו {0} מתוך {1}"

msgctxt "Rust"
msgid "Skipped {n} duplicate."
msgid_plural "Skipped {n} duplicates."
msgstr[0] "דולג "
"על כפילות אחת."
msgstr[1] "דולגו {n} כפילויות."

msgid "Untranslated"
msgstr ""
"#,
        );
        assert_eq!(messages["Sent {0} of {1}"], ["נשלחו {0} מתוך {1}"]);
        assert_eq!(
            messages["Skipped {n} duplicate.\u{4}Skipped {n} duplicates."],
            ["דולג על כפילות אחת.", "דולגו {n} כפילויות."]
        );
        assert!(!messages.contains_key("Untranslated"));
        assert_eq!(format("{0} of {1}", &[&2, &"three"]), "2 of three");
        assert_eq!(
            trn!("Skipped {n} duplicate.", "Skipped {n} duplicates.", 3),
            "Skipped 3 duplicates."
        );
        assert!(is_right_to_left("he_IL.UTF-8"));
        assert!(!is_right_to_left("en-US"));
    }
}
