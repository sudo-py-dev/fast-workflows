//! Install the Slint extractor with `cargo install --locked slint-tr-extractor@1.19.0`.
//! Run `cargo run --locked -p fast-workflows-i18n` to refresh the template or
//! pass `-- --check` to verify the catalogs against the current source.

use proc_macro2::{TokenStream, TokenTree};
use rspolib::{POEntry, POFile, escaping::escape, pofile};
use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use syn::{LitStr, Token, parse::Parser};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type RustMessages = BTreeMap<(String, Option<String>), PathBuf>;
const CATALOG: &str = "fast-workflows.po";
const TEMPLATE: &str = "translations/fast-workflows.pot";

fn files_in(dir: &Path, extension: &str, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            files_in(&path, extension, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == extension) {
            files.push(path);
        }
    }
    Ok(())
}

fn collect_rust_messages(
    tokens: TokenStream,
    path: &Path,
    messages: &mut RustMessages,
) -> Result<()> {
    let tokens: Vec<_> = tokens.into_iter().collect();
    for triple in tokens.windows(3) {
        let [
            TokenTree::Ident(name),
            TokenTree::Punct(bang),
            TokenTree::Group(args),
        ] = triple
        else {
            continue;
        };
        let plural = name == "trn";
        if bang.as_char() != '!' || (!plural && name != "tr") {
            continue;
        }
        let (one, other) = (|input: syn::parse::ParseStream<'_>| {
            let one = input.parse::<LitStr>()?.value();
            let other = if plural {
                input.parse::<Token![,]>()?;
                Some(input.parse::<LitStr>()?.value())
            } else {
                None
            };
            input.parse::<TokenStream>()?;
            Ok((one, other))
        })
        .parse2(args.stream())
        .map_err(|error| {
            format!(
                "{}: {name}! expects literal messages: {error}",
                path.display()
            )
        })?;
        messages.entry((one, other)).or_insert_with(|| path.into());
    }
    for token in tokens {
        if let TokenTree::Group(group) = token {
            collect_rust_messages(group.stream(), path, messages)?;
        }
    }
    Ok(())
}

fn extract(root: &Path, output: &Path) -> Result<()> {
    let mut slint_files = Vec::new();
    files_in(&root.join("ui"), "slint", &mut slint_files)?;
    slint_files.sort();
    let relative_files = slint_files
        .iter()
        .map(|path| path.strip_prefix(root))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let status = Command::new("slint-tr-extractor")
        .current_dir(root)
        .args(relative_files)
        .arg("-o")
        .arg(output)
        .status()?;
    if !status.success() {
        return Err(format!("slint-tr-extractor failed with {status}").into());
    }

    let mut rust_files = Vec::new();
    files_in(&root.join("src"), "rs", &mut rust_files)?;
    rust_files.sort();
    let mut messages = BTreeMap::new();
    for file in rust_files {
        if matches!(
            file.file_name().and_then(|name| name.to_str()),
            Some("tests.rs" | "preview.rs")
        ) {
            continue;
        }
        let source = fs::read_to_string(&file)?;
        let source = source
            .split_once("#[cfg(test)]\nmod tests")
            .map_or(source.as_str(), |(code, _)| code);
        let path = file.strip_prefix(root)?;
        let tokens = source
            .parse()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        collect_rust_messages(tokens, path, &mut messages)?;
    }

    let mut template = fs::read_to_string(output)?;
    for ((one, other), path) in &messages {
        writeln!(template, "\n#: {}", path.display())?;
        writeln!(template, "msgctxt \"Rust\"\nmsgid \"{}\"", escape(one))?;
        if let Some(other) = other {
            writeln!(
                template,
                "msgid_plural \"{}\"\nmsgstr[0] \"\"\nmsgstr[1] \"\"",
                escape(other)
            )?;
        } else {
            writeln!(template, "msgstr \"\"")?;
        }
    }
    fs::write(output, template)?;
    println!(
        "Extracted messages from {} Slint files and {} Rust messages.",
        slint_files.len(),
        messages.len()
    );
    Ok(())
}

fn translation_problem(
    message: &POEntry,
    entry: Option<&POEntry>,
    plurals: usize,
) -> Option<&'static str> {
    let Some(entry) = entry else {
        return Some("missing translation");
    };
    if entry.fuzzy() {
        Some("fuzzy translation")
    } else if entry.msgid_plural != message.msgid_plural {
        Some("plural source text has changed")
    } else if message.msgid_plural.is_some() {
        (entry.msgstr_plural.len() != plurals
            || entry
                .msgstr_plural
                .iter()
                .any(|form| form.trim().is_empty()))
        .then_some("missing plural translation")
    } else {
        entry
            .msgstr
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
            .then_some("empty translation")
    }
}

fn catalog_problems(source: &POFile, catalog: &POFile) -> Result<Vec<String>> {
    let plurals = catalog
        .metadata
        .get("Plural-Forms")
        .and_then(|value| {
            value
                .split(';')
                .filter_map(|rule| rule.split_once('='))
                .find(|(field, _)| field.trim() == "nplurals")
        })
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .filter(|&count| count > 0)
        .ok_or("invalid or missing nplurals")?;
    let mut entries = HashMap::new();
    for entry in catalog.entries.iter().filter(|entry| !entry.obsolete) {
        let key = (entry.msgctxt.as_deref(), entry.msgid.as_str());
        if entries.insert(key, entry).is_some() {
            return Err(format!("duplicate entry {key:?}").into());
        }
    }

    let mut issues = Vec::new();
    for message in &source.entries {
        let key = (message.msgctxt.as_deref(), message.msgid.as_str());
        if let Some(problem) = translation_problem(message, entries.get(&key).copied(), plurals) {
            let context = key.0.unwrap_or("no context");
            issues.push(format!("{problem} [{context}] {:?}", key.1));
        }
    }
    Ok(issues)
}

fn check(root: &Path) -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let template = temporary.path().join("fast-workflows.pot");
    extract(root, &template)?;
    let source = pofile(template.as_path())?;
    let mut catalogs = Vec::new();
    files_in(&root.join("translations"), "po", &mut catalogs)?;
    catalogs.retain(|path| path.ends_with(Path::new("LC_MESSAGES").join(CATALOG)));
    catalogs.sort();
    if catalogs.is_empty() {
        return Err("No translation catalogs found.".into());
    }

    let mut problems = Vec::new();
    for path in &catalogs {
        let relative = path.strip_prefix(root)?.display();
        let catalog = pofile(path.as_path())?;
        match catalog_problems(&source, &catalog) {
            Ok(issues) => problems.extend(
                issues
                    .into_iter()
                    .map(|issue| format!("{relative}: {issue}")),
            ),
            Err(error) => problems.push(format!("{relative}: {error}")),
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("\n").into());
    }
    println!(
        "Verified {} messages in {} translation catalog(s).",
        source.entries.len(),
        catalogs.len()
    );
    Ok(())
}

fn run() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => extract(&root, &root.join(TEMPLATE)),
        [flag] if flag == "--check" => check(&root),
        _ => Err("Usage: cargo run --locked -p fast-workflows-i18n -- [--check]".into()),
    }
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("{error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_nested_macros_and_ignores_comments_and_strings() {
        let source = r##"
            // tr!("comment")
            let example = "tr!(\"example\")";
            consume!(tr!("Nested"), trn!(r#"One item"#, "Many items", count));
        "##;
        let mut messages = BTreeMap::new();
        collect_rust_messages(
            source.parse().unwrap(),
            Path::new("src/main.rs"),
            &mut messages,
        )
        .unwrap();
        assert_eq!(
            messages.into_keys().collect::<Vec<_>>(),
            [
                ("Nested".into(), None),
                ("One item".into(), Some("Many items".into()))
            ]
        );
    }

    #[test]
    fn reports_incomplete_catalog_entries() {
        let template = pofile(
            r#"msgctxt "HomePage"
msgid "Missing"
msgstr ""

msgctxt "HomePage"
msgid "Pending review"
msgstr ""

msgctxt "Rust"
msgid "Empty"
msgstr ""

msgctxt "HomePage"
msgid "One workspace"
msgid_plural "Many workspaces"
msgstr[0] ""
msgstr[1] ""

msgctxt "HomePage"
msgid "Translated"
msgstr ""
"#,
        )
        .unwrap();
        let catalog = pofile(
            r#"msgid ""
msgstr ""
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

#, fuzzy
msgctxt "HomePage"
msgid "Pending review"
msgstr "ממתין לבדיקה"

msgctxt "Rust"
msgid "Empty"
msgstr ""

msgctxt "HomePage"
msgid "One workspace"
msgid_plural "Many workspaces"
msgstr[0] "סביבת עבודה אחת"
msgstr[1] ""

msgctxt "HomePage"
msgid "Translated"
msgstr "מתורגם"
"#,
        )
        .unwrap();
        assert_eq!(
            catalog_problems(&template, &catalog).unwrap(),
            [
                "missing translation [HomePage] \"Missing\"",
                "fuzzy translation [HomePage] \"Pending review\"",
                "empty translation [Rust] \"Empty\"",
                "missing plural translation [HomePage] \"One workspace\"",
            ]
        );
    }
}
