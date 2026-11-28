#!/usr/bin/env python3
"""Regenerate translations/fast-workflows.pot from the Slint UI and the Rust sources.

Run from the repository root after changing any user-facing text:

    cargo install --locked slint-tr-extractor@1.19.0
    python3 tools/extract-strings.py
    msgmerge --update translations/he/LC_MESSAGES/fast-workflows.po translations/fast-workflows.pot

Rust strings come from `tr!` and `trn!` and use the "Rust" message context.
"""
import glob
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
POT = ROOT / "translations" / "fast-workflows.pot"
STRING = r'"((?:[^"\\]|\\.)*)"'

slint_files = sorted(str(path.relative_to(ROOT)) for path in ROOT.glob("ui/**/*.slint"))
subprocess.run(["slint-tr-extractor", *slint_files, "-o", str(POT)], cwd=ROOT, check=True)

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
POT.write_text(POT.read_text().rstrip("\n") + "\n\n" + "\n".join(entries))
print(f"{POT.relative_to(ROOT)}: {len(slint_files)} Slint files, {len(messages)} Rust messages")
