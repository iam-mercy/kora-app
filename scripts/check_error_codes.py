#!/usr/bin/env python3
"""Verify docs/error-codes.md matches the contract error enums.

The document is the reference clients use to map a numeric contract error
back to a variant. A renumbered enum that the document does not follow is a
silent breaking change, so this script parses both sides and compares them.

Input paths are injectable so the checker can be exercised against fixtures
independently of the live repository. Defaults preserve the historical
behaviour (repository root relative to this script).
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOC = ROOT / "docs" / "error-codes.md"
SOURCES = [
    ROOT / "stellar-contracts" / "src" / "lib.rs",
    ROOT / "stellar-contracts" / "contracts" / "pet-transfer-adoption" / "src" / "lib.rs",
    ROOT / "stellar-contracts" / "contracts" / "pet-transfer-adoption" / "src" / "escrow.rs",
    ROOT / "stellar-contracts" / "contracts" / "pet-transfer-adoption" / "src" / "vet_registry.rs",
]

# `#[contracterror]` enums look like:
#   #[contracterror]
#   #[repr(u32)]
#   pub enum PetTransferError {
#       NotOwner = 1,
#       ...
#   }
ENUM_RE = re.compile(r"#\[contracterror\][\s\S]*?pub enum (\w+)\s*\{([\s\S]*?)\}")
VARIANT_RE = re.compile(r"^\s*(\w+)\s*=\s*(\d+)\s*,", re.MULTILINE)

# Document rows look like: `| 1 | `NotOwner` | ... |`
ROW_RE = re.compile(r"^\|\s*(\d+)\s*\|\s*`?(\w+)`?\s*\|", re.MULTILINE)
# Each enum table is preceded by: <!-- check-error-codes: enum=Name file=path -->
ANCHOR_RE = re.compile(r"<!--\s*check-error-codes:\s*enum=(\w+)\s+file=(\S+)\s*-->")
SECTION_END_RE = re.compile(r"^#{1,3}\s|<!--\s*check-error-codes:", re.MULTILINE)


SEED_ANCHOR_RE = re.compile(r"<!--\s*check-error-codes:\s*seed-messages\s*-->")
SEED_FN = "initialize_error_messages"
SEED_LANGUAGES = ("en", "es")
SEED_TUPLE_RE = re.compile(r'\(\s*(\d+)\s*,\s*"((?:[^"\\]|\\[\s\S])*)"\s*\)')
RAW_SEED_RE = re.compile(r'\(\s*\d+\s*,\s*b?r#*"')
SIMPLE_ESCAPES = {"n": "\n", "r": "\r", "t": "\t", "\\": "\\", "0": "\0", "'": "'", '"': '"'}


class UnsupportedLiteral(ValueError):
    pass


def line_of(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def decode_rust_string(raw: str) -> str:
    """Decode the body of a normal Rust string literal (without the quotes)."""
    out: list[str] = []
    i = 0
    while i < len(raw):
        ch = raw[i]
        if ch != "\\":
            out.append(ch)
            i += 1
            continue
        i += 1
        esc = raw[i] if i < len(raw) else ""
        if esc in SIMPLE_ESCAPES:
            out.append(SIMPLE_ESCAPES[esc])
            i += 1
        elif esc == "x" and re.fullmatch(r"[0-7][0-9a-fA-F]", raw[i + 1 : i + 3]):
            out.append(chr(int(raw[i + 1 : i + 3], 16)))
            i += 3
        elif esc == "u" and (m := re.match(r"\{([0-9a-fA-F_]{1,13})\}", raw[i + 1 :])):
            out.append(chr(int(m.group(1).replace("_", ""), 16)))
            i += 1 + m.end()
        elif esc in ("\n", "\r"):
            # Line continuation: drop the newline and leading whitespace of the next line.
            i += 1
            while i < len(raw) and raw[i] in " \t\r\n":
                i += 1
        else:
            raise UnsupportedLiteral(f"unsupported escape sequence '\\{esc}'")
    return "".join(out)


def _scan_rust_token(text: str, i: int) -> tuple[str, int]:
    """Advance past one Rust comment, string/char literal, or single character."""
    n = len(text)
    if text.startswith("//", i):
        j = text.find("\n", i)
        return "comment", n if j < 0 else j
    if text.startswith("/*", i):
        j = text.find("*/", i + 2)
        return "comment", n if j < 0 else j + 2
    if text[i] == '"':
        j = i + 1
        while j < n and text[j] != '"':
            j += 2 if text[j] == "\\" else 1
        return "string", min(j + 1, n)
    if text[i] == "'" and (cm := re.match(r"'(?:\\.[^']*|[^'\\])'", text[i:])):
        return "char", i + cm.end()
    return "other", i + 1


def strip_comments(text: str) -> str:
    """Replace Rust comments with spaces while preserving newlines and string literals."""
    out: list[str] = []
    i, n = 0, len(text)
    while i < n:
        kind, next_i = _scan_rust_token(text, i)
        segment = text[i:next_i]
        out.append(re.sub(r"[^\n]", " ", segment) if kind == "comment" else segment)
        i = next_i
    return "".join(out)


def function_body(text: str, name: str) -> tuple[int, str] | None:
    """Return (offset, body) of the balanced `{...}` body of `fn name`."""
    m = re.search(rf"\bfn\s+{re.escape(name)}\b", text)
    if not m:
        return None
    i = text.find("{", m.end())
    if i < 0:
        return None
    start, depth, n = i, 0, len(text)
    while i < n:
        kind, next_i = _scan_rust_token(text, i)
        if kind == "other":
            c = text[i]
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    return start, text[start + 1 : i]
        i = next_i
    return None


def parse_sources(sources: list[Path]) -> dict[tuple[str, str], list[tuple[int, str]]]:
    """Return {(enum_name, file): [(discriminant, variant), ...]} in source order.

    A sequence (not a dict) is kept so repeated discriminants stay visible.
    """
    enums: dict[tuple[str, str], list[tuple[int, str]]] = {}
    for source in sources:
        try:
            file = source.resolve().relative_to(ROOT).as_posix()
        except ValueError:
            file = source.as_posix()
        text = source.read_text(encoding="utf-8")
        for name, body in ENUM_RE.findall(text):
            enums[(name, file)] = [
                (int(code), variant) for variant, code in VARIANT_RE.findall(body)
            ]
    return enums


def parse_document(doc: Path, problems: list[str]):
    """Read enum tables and the optional seeded-message table."""
    text = doc.read_text(encoding="utf-8")
    tables = {}
    for match in ANCHOR_RE.finditer(text):
        key = (match.group(1), match.group(2))
        if key in tables:
            line = line_of(text, match.start())
            problems.append(
                f"{doc.name}:{line}: duplicate enum anchor {key[0]} ({key[1]}); "
                f"first anchor is at line {tables[key][0]}"
            )
            continue
        end = SECTION_END_RE.search(text, match.end())
        section = text[match.end() : end.start() if end else len(text)]
        tables[key] = (line_of(text, match.start()), [
            (int(code), variant) for code, variant in ROW_RE.findall(section)
        ])

    seeds = None
    seed_anchor_line = None
    lines = text.splitlines()
    for idx, line in enumerate(lines):
        if not SEED_ANCHOR_RE.search(line):
            continue
        if seed_anchor_line is not None:
            problems.append(
                f"{doc.name}:{idx + 1}: duplicate seed-messages anchor; "
                f"first anchor is at line {seed_anchor_line}"
            )
            continue
        seed_anchor_line = idx + 1
        seeds = {}
        for row_line, cells in table_rows(lines, idx):
            if len(cells) < 3:
                continue
            key = (int(cells[0]), cells[1].strip("`"))
            if key in seeds:
                problems.append(
                    f"{doc.name}:{row_line}: duplicate seeded message key {key}; "
                    f"first row is at line {seeds[key][0]}"
                )
                continue
            seeds[key] = (row_line, cells[2])
    return tables, seeds


def table_rows(lines: list[str], anchor_idx: int) -> list[tuple[int, list[str]]]:
    """Return (line_number, cells) for data rows following an anchor.

    Rows are collected until the next anchor or a `##`/`###` heading, so an enum
    table may be split under `####` sub-headings.
    """
    rows: list[tuple[int, list[str]]] = []
    for i in range(anchor_idx + 1, len(lines)):
        line = lines[i].strip()
        if line.startswith("<!--") or re.match(r"#{1,3}\s", line) or line == "---":
            break
        if line.startswith("|"):
            cells = [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", line)[1:-1]]
            if cells and cells[0].isdigit():
                rows.append((i + 1, cells))
    return rows


def find_duplicates(pairs: list[tuple[int, str]]) -> list[str]:
    """Describe every repeated discriminant or variant name in a sequence."""
    problems: list[str] = []
    for index, label in ((0, "discriminant"), (1, "variant")):
        seen: set = set()
        reported: set = set()
        for pair in pairs:
            value = pair[index]
            if value in seen and value not in reported:
                reported.add(value)
                problems.append(f"{label} {value} appears more than once")
            seen.add(value)
    return problems


def _same_file(anchor_file: str, source_file: str) -> bool:
    return anchor_file == source_file or source_file.endswith("/" + anchor_file)


def seeded_messages(source: Path, problems: list[str]) -> dict[tuple[int, str], tuple[int, str]]:
    """Return {(code, lang): (line, message)} seeded by initialize_error_messages."""
    text = source.read_text(encoding="utf-8")
    found = function_body(text, SEED_FN)
    if found is None:
        problems.append(f"{source.name}: cannot find the body of {SEED_FN}")
        return {}
    offset, body = found
    # Blank out comments outside string/char literals so commented-out rows are
    # ignored while keeping offsets stable.
    body = strip_comments(body)
    for m in RAW_SEED_RE.finditer(body):
        problems.append(
            f"{source.name}:{line_of(text, offset + 1 + m.start())}: raw string literals "
            f"are not supported in seeded messages; use a normal string literal"
        )
    seeds: dict[tuple[int, str], tuple[int, str]] = {}
    for m in SEED_TUPLE_RE.finditer(body):
        line = line_of(text, offset + 1 + m.start())
        try:
            message = decode_rust_string(m.group(2))
        except UnsupportedLiteral as err:
            problems.append(f"{source.name}:{line}: seeded message {m.group(1)}: {err}")
            continue
        for lang in SEED_LANGUAGES:
            key = (int(m.group(1)), lang)
            if key in seeds:
                problems.append(
                    f"{source.name}:{line}: duplicate seeded message key {key}; "
                    f"first defined at line {seeds[key][0]}"
                )
                continue
            seeds[key] = (line, message)
    return seeds


def check(
    doc: Path = DOC,
    sources: list[Path] | None = None,
    seed_source: Path | None = None,
) -> list[str]:
    """Return a list of human-readable problems; empty means the document is valid."""
    if sources is None:
        sources = SOURCES
    if not sources:
        return ["no contract sources provided"]
    if seed_source is None:
        seed_source = sources[0]

    problems: list[str] = []
    enums = parse_sources(sources)
    tables, doc_seeds = parse_document(doc, problems)

    if not enums:
        problems.append("no #[contracterror] enums found in the contract sources")
        return problems

    enum_anchors: dict[tuple[str, str], list[tuple[str, str]]] = {}
    for key, (line, _) in sorted(tables.items(), key=lambda item: item[1][0]):
        name, anchor_file = key
        if key in enums:
            target = key
        else:
            candidates = sorted(
                k for k in enums if k[0] == name and _same_file(anchor_file, k[1])
            )
            if not candidates:
                problems.append(f"{doc.name}:{line}: no enum {name} found in {anchor_file}")
                continue
            if len(candidates) > 1:
                matches = ", ".join(file for _, file in candidates)
                problems.append(
                    f"{doc.name}:{line}: ambiguous enum anchor {name} ({anchor_file}); "
                    f"matches {matches}"
                )
                continue
            target = candidates[0]
        enum_anchors.setdefault(target, []).append(key)

    for (name, file), pairs in sorted(enums.items()):
        for problem in find_duplicates(pairs):
            problems.append(f"{name} in {file}: {problem} in the contract source")

        anchors = enum_anchors.get((name, file), [])
        if not anchors:
            problems.append(f"{doc.name} has no anchor for {name} ({file})")
            continue

        if (name, file) in anchors:
            key = (name, file)
        else:
            key = anchors[0]
        for extra in anchors:
            if extra != key:
                line, _ = tables[extra]
                problems.append(
                    f"{doc.name}:{line}: duplicate enum anchor for {name} ({file}); "
                    f"already anchored by {key[1]}"
                )

        _, rows = tables[key]
        for problem in find_duplicates(rows):
            problems.append(f"{name} table in {doc.name}: {problem}")

        documented = dict(rows)
        for code, variant in sorted(set(pairs)):
            documented_variant = documented.get(code)
            if documented_variant is None:
                problems.append(f"{name}::{variant} = {code} is missing from {doc.name}")
            elif documented_variant != variant:
                problems.append(
                    f"{name} discriminant {code} is {variant} in the contract "
                    f"but {documented_variant} in {doc.name}"
                )
        for code in sorted(set(documented) - {code for code, _ in pairs}):
            problems.append(f"{name} code {code} is documented but not in the contract")

    if doc_seeds is not None:
        src_seeds = seeded_messages(seed_source, problems)
        for key, (line, message) in sorted(src_seeds.items()):
            if key not in doc_seeds:
                problems.append(f"seeded message {key} is missing from {doc.name}")
            elif doc_seeds[key][1] != message:
                problems.append(
                    f"seeded message {key} is {message!r} in the contract "
                    f"but {doc_seeds[key][1]!r} in {doc.name}:{doc_seeds[key][0]}"
                )
        for key, (line, _) in sorted(doc_seeds.items()):
            if key not in src_seeds:
                problems.append(f"{doc.name}:{line}: seeded message {key} is not seeded by the contract")

    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--doc",
        type=Path,
        default=DOC,
        help="path to the error code document (default: docs/error-codes.md)",
    )
    parser.add_argument(
        "--source",
        type=Path,
        action="append",
        dest="sources",
        help="contract source file to scan (repeatable; default: repository sources)",
    )
    args = parser.parse_args(argv)

    try:
        problems = check(args.doc, args.sources)
    except OSError as err:
        detail = f"{err.filename}: {err.strerror}" if err.filename and err.strerror else str(err)
        print(f"error: {detail}", file=sys.stderr)
        return 1
    if problems:
        for problem in problems:
            print(f"error: {problem}", file=sys.stderr)
        return 1

    print("error code documentation matches the contract enums")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
