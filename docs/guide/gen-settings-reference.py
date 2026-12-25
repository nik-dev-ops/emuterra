#!/usr/bin/env python3
"""Generate `settings-reference.md` from the settings schema, via the CLI.

The script runs `emt config dump-schema`, which prints one line per key:

    key | type | default | range | description

Usage:

    python3 docs/guide/gen-settings-reference.py            # writes the page
    python3 docs/guide/gen-settings-reference.py --check    # exit 1 if stale

By default it runs the CLI through `cargo run`. Pass `--binary <path>` to use an
already built `emuterra` instead. It needs only the Python standard library.

The descriptions are copied exactly as the schema prints them. The output is
deterministic: keys and sections are sorted and there are no timestamps. Do not
edit the generated page by hand.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent.parent
PAGE = HERE / "settings-reference.md"

def schema_text(binary: str | None) -> str:
    """The CLI's schema dump, read as UTF-8 on every platform.
    """
    if binary:
        cmd = [binary, "config", "dump-schema"]
    else:
        cmd = ["cargo", "run", "-q", "-p", "emuterra-cli", "--", "config", "dump-schema"]
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd=REPO, encoding="utf-8")
    if proc.returncode != 0:
        sys.exit(f"the CLI failed ({proc.returncode}):\n{proc.stderr.strip()}")
    return proc.stdout


def version_line(binary: str | None) -> str:
    """`emuterra 0.1.0 (schema 1)`: the program version and schema, without the commit or date.
    """
    cmd = [binary, "version"] if binary else [
        "cargo", "run", "-q", "-p", "emuterra-cli", "--", "version",
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, cwd=REPO, encoding="utf-8")
    text = proc.stdout.strip() or "unknown"
    schema = re.search(r"schema (\d+)", text)
    program = re.match(r"(\S+ \S+)", text)
    if schema and program:
        return f"{program.group(1)} (schema {schema.group(1)})"
    return text


def parse(dump: str) -> list[tuple[str, str, str, str, str]]:
    """`key | type | default | range | description` → five fields.

    `split(" | ", 4)` and not a plain split: an enum key's allowed values are
    themselves `|`-joined and live in the last column, so splitting it would
    turn one key into several rows.
    """
    rows = []
    for line in dump.splitlines():
        if not line or line.startswith("#"):
            continue
        parts = [p.strip() for p in line.split(" | ", 4)]
        if len(parts) != 5:
            sys.exit(f"the schema line has {len(parts)} fields, not 5: {line!r}")
        rows.append(tuple(parts))
    if not rows:
        sys.exit("the schema dump was empty — nothing to generate")
    return rows


def allowed_from_doc(doc: str) -> tuple[str, str]:
    """`(allowed, description)`.

    Two shapes reach here, both from the enum helper in `defaults.rs`:

    * `ask | auto-safe | auto` — the whole doc **is** the list;
    * `auto | always | never — when the scrollbar is drawn` — the list, then an
      em dash, then the explanation.

    The second is split on the first ` — `; the first is recognised because every
    alternative is a short token and the whole string is one `|`-joined run of
    them. Anything else is free text and is left alone.
    """
    head, sep, tail = doc.partition(" — ")
    if sep and " | " in head:
        return head.replace(" | ", ", "), tail
    parts = doc.split(" | ")
    if len(parts) > 1 and all(p and len(p) <= 24 and " " not in p for p in parts):
        return ", ".join(parts), ""
    return "", doc


def cell(text: str) -> str:
    """A Markdown table cell: a pipe would end the row."""
    return text.replace("|", "\\|")


# A **note** under a key, for the ones whose risk a table row cannot carry.
#
# The table is the schema's own words; a note is the **page's** words, and it
# exists for the keys whose meaning is a risk a person has to be told about.
NOTES: dict[str, str] = {
    "ssh.host_key_changed": (
        "**The risk.** A host whose key **changed** is the one case in SSH that "
        "can be an attack: somebody between you and the host may be the one "
        "answering. The default (`ask`) shows both fingerprints and waits for "
        "you. `accept-and-log` applies only to the hosts named in "
        "`ssh.accept_and_log_hosts`: it connects without trusting the new key "
        "(nothing is written to `known_hosts`), sends no password or "
        "keyboard-interactive answer to it (only a public key is tried), and "
        "writes the host, the old and the new fingerprint and the time to "
        "`<config>/logs/host-key-audit.jsonl` — **nothing is shown**. Use "
        "it only when you know why the key changed (a rebuilt host, a moved "
        "one). A replacement you confirm yourself keeps the old `known_hosts` "
        "line as a dated comment."
    ),
}


def render(rows: list[tuple[str, str, str, str, str]], version: str) -> str:
    sections: dict[str, list[tuple[str, str, str, str, str, str]]] = {}
    for key, kind, default, rng, doc in rows:
        allowed, description = allowed_from_doc(doc)
        section = key.split(".", 1)[0]
        sections.setdefault(section, []).append(
            (key, kind, default, rng, allowed, description)
        )

    total = len(rows)

    out = []
    out.append("# Settings reference")
    out.append("")
    out.append(
        "<!-- GENERATED FILE — do not edit it by hand.  -->"
    )
    out.append("")
    out.append(
        f"All {total} settings keys, grouped by section, for `{version}`. "
        "Read a key with `emt config get <key>` and write it with "
        "`emt config set <key> <value>`."
    )
    out.append("")
    out.append("## The columns")
    out.append("")
    out.append("| Column | Meaning |")
    out.append("|---|---|")
    out.append("| Key | The key's name in `settings.toml`. |")
    out.append("| Type | `bool`, `int`, `float`, `string` or `list`. |")
    out.append("| Default | The value used when `settings.toml` does not name one. |")
    out.append(
        "| Range | For numbers, `min..max`. A number outside the range is set to the "
        "nearest bound, with a warning. |"
    )
    out.append(
        "| Allowed | For keys with fixed choices, the accepted values. Any other value "
        "is rejected. |"
    )
    out.append("| Description | What the key does. |")
    out.append("")

    for section in sorted(sections):
        n = len(sections[section])
        out.append(f"## `{section}` — {n} key{'' if n == 1 else 's'}")
        out.append("")
        out.append("| Key | Type | Default | Range | Allowed | Description |")
        out.append("|---|---|---|---|---|---|")
        for key, kind, default, rng, allowed, description in sections[section]:
            out.append(
                f"| `{key}` | {kind} | `{cell(default)}` | {rng or '—'} | "
                f"{cell(allowed) if allowed else '—'} | {cell(description)} |"
            )
        out.append("")
        for key, kind, *_ in sections[section]:
            note = NOTES.get(key)
            if note:
                out.append(f"**`{key}`** — {note}")
                out.append("")

    return "\n".join(out)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--binary", help="a built emuterra to read the schema from")
    ap.add_argument(
        "--check",
        action="store_true",
        help="exit 1 if the page on disk is not what this script generates",
    )
    args = ap.parse_args()

    text = render(parse(schema_text(args.binary)), version_line(args.binary))
    if args.check:
        if not PAGE.is_file():
            print(f"{PAGE.name} does not exist")
            return 1
        current = PAGE.read_text(encoding="utf-8")
        if current != text:
            print(f"{PAGE.name} is stale — re-run without --check")
            return 1
        print(f"{PAGE.name} is up to date")
        return 0

    # **`newline="\n"`, and not `write_text`.** `.gitattributes` says
    # `* text=auto eol=lf`, and `Path.write_text` opens in text mode with the
    # platform's own line ending — on Windows that turns every line of a
    # generated page into CRLF, git then rewrites the file on the next touch,
    # and a page that is regenerated on one platform is never the page the
    # other platform committed.
    with PAGE.open("w", encoding="utf-8", newline="\n") as page:
        page.write(text)
    print(f"wrote {PAGE.relative_to(REPO)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())