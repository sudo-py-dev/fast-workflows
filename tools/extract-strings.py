#!/usr/bin/env python3
"""Regenerate translations/fast-workflows.pot from the Slint UI and the Rust sources.

Run from the repository root after changing any user-facing text:

    cargo install --locked slint-tr-extractor@1.19.0
    python3 tools/extract-strings.py
    msgmerge --update translations/he/LC_MESSAGES/fast-workflows.po translations/fast-workflows.pot

Run `python3 tools/extract-strings.py --check` with polib installed to verify
all translations against a fresh extraction without changing the template.

Rust strings come from `tr!` and `trn!` and use the "Rust" message context.
"""
import argparse
import glob
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
POT = ROOT / "translations" / "fast-workflows.pot"
STRING = r'"((?:[^"\\]|\\.)*)"'


def extract(output):
    slint_files = sorted(str(path.relative_to(ROOT)) for path in ROOT.glob("ui/**/*.slint"))
    subprocess.run(["slint-tr-extractor", *slint_files, "-o", str(output)], cwd=ROOT, check=True)

    messages = {}
    for path in sorted(glob.glob(str(ROOT / "src" / "**" / "*.rs"), recursive=True)):
        if path.endswith(("tests.rs", "preview.rs")):
            continue
        source = Path(path).read_text()
        test_module = source.find("#[cfg(test)]\nmod tests")
        if test_module >= 0:
            source = source[:test_module]
        if path.endswith("i18n.rs"):
            source = source[source.index("pub(crate) use"):]
        where = str(Path(path).relative_to(ROOT))
        for match in re.finditer(r"trn!\(\s*" + STRING + r",\s*" + STRING, source):
            messages.setdefault((match[1], match[2]), where)
        for match in re.finditer(r"(?<!n)tr!\(\s*" + STRING, source):
            messages.setdefault((match[1], None), where)

    entries = []
    for (one, other), where in messages.items():
        entry = f'#: {where}\nmsgctxt "Rust"\nmsgid "{one}"\n'
        if other:
            entry += f'msgid_plural "{other}"\nmsgstr[0] ""\nmsgstr[1] ""\n'
        else:
            entry += 'msgstr ""\n'
        entries.append(entry)
    output.write_text(output.read_text().rstrip("\n") + "\n\n" + "\n".join(entries))
    print(f"{output.name}: {len(slint_files)} Slint files, {len(messages)} Rust messages")


def check_translations(template):
    import polib

    source = polib.pofile(str(template), check_for_duplicates=True)
    catalogs = sorted(POT.parent.glob("*/LC_MESSAGES/fast-workflows.po"))
    if not catalogs:
        raise SystemExit("No translation catalogs found.")

    errors = []
    for path in catalogs:
        catalog = polib.pofile(str(path), check_for_duplicates=True)
        entries = {(entry.msgctxt, entry.msgid): entry for entry in catalog if not entry.obsolete}
        plural_forms = re.search(r"\bnplurals\s*=\s*(\d+)", catalog.metadata.get("Plural-Forms", ""))
        if not plural_forms or int(plural_forms[1]) < 1:
            errors.append(f"{path.relative_to(ROOT)}: invalid or missing nplurals")
            continue
        plural_slots = set(range(int(plural_forms[1])))
        for message in source:
            entry = entries.get((message.msgctxt, message.msgid))
            if entry is None:
                problem = "missing translation"
            elif "fuzzy" in entry.flags:
                problem = "fuzzy translation"
            elif entry.msgid_plural != message.msgid_plural:
                problem = "plural source text has changed"
            elif message.msgid_plural and (
                set(entry.msgstr_plural) != plural_slots
                or not all(value.strip() for value in entry.msgstr_plural.values())
            ):
                problem = "missing plural translation"
            elif not message.msgid_plural and not entry.msgstr.strip():
                problem = "empty translation"
            else:
                continue
            context = f" [{message.msgctxt}]" if message.msgctxt else ""
            errors.append(f"{path.relative_to(ROOT)}: {problem}{context} {message.msgid!r}")
    if errors:
        raise SystemExit("\n".join(errors))
    print(f"Verified {len(source)} messages in {len(catalogs)} translation catalog(s).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="validate catalogs against the source")
    if parser.parse_args().check:
        with tempfile.TemporaryDirectory() as directory:
            template = Path(directory) / POT.name
            extract(template)
            check_translations(template)
    else:
        extract(POT)
