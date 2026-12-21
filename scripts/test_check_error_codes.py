import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import check_error_codes as c

RS = "#[contracterror]\n#[repr(u32)]\npub enum E {\n%s}\n"
ANCHOR = "<!-- check-error-codes: enum=E file=lib.rs -->\n\n| Code | Variant |\n|--|--|\n"


def run(rs_body, doc_text):
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "lib.rs").write_text(RS % rs_body)
        (d / "doc.md").write_text(doc_text)
        return c.check(d / "doc.md", [d / "lib.rs"])


class CheckErrorCodes(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(run("    A = 1,\n    B = 2,\n", ANCHOR + "| 1 | `A` |\n| 2 | `B` |\n"), [])

    def test_source_collision(self):
        p = run("    A = 1,\n    B = 1,\n", ANCHOR + "| 1 | `A` |\n")
        self.assertTrue(any("discriminant 1 appears more than once" in x for x in p))

    def test_all_anchors_removed(self):
        p = run("    A = 1,\n", "# Doc\n\n| 1 | `A` |\n")
        self.assertTrue(any("no anchor for E" in x for x in p))

    def test_identical_duplicate_row(self):
        p = run("    A = 1,\n", ANCHOR + "| 1 | `A` |\n| 1 | `A` |\n")
        self.assertTrue(any("table" in x and "more than once" in x for x in p))

    def test_conflicting_duplicate_row(self):
        p = run("    A = 1,\n    B = 2,\n", ANCHOR + "| 1 | `A` |\n| 1 | `B` |\n| 2 | `B` |\n")
        self.assertTrue(any("discriminant 1 appears" in x for x in p))
        self.assertTrue(any("variant B appears" in x for x in p))


ENUM_SRC = "#[contracterror]\n#[repr(u32)]\npub enum E {\n    A = 1,\n}\n"


def seed_src(rows: str, extra: str = "") -> str:
    return (
        ENUM_SRC
        + "/// doc\npub fn initialize_error_messages(env: Env) {\n"
        + f"    let defaults = [\n{rows}\n    ];\n    // }} comment brace\n    let s = \"}}\";\n}}\n"
        + extra
    )


def doc_text(enum_tables: str = "", seeds: str = "") -> str:
    out = enum_tables or (
        "<!-- check-error-codes: enum=E file=lib.rs -->\n\n| Code | Variant |\n|--|--|\n| 1 | `A` |\n"
    )
    if seeds:
        out += "\n<!-- check-error-codes: seed-messages -->\n\n| Code | Language | Msg |\n|--|--|--|\n" + seeds
    return out


class CheckTest(unittest.TestCase):
    def run_check(self, src: str, doc: str) -> list[str]:
        with tempfile.TemporaryDirectory() as d:
            sp, dp = Path(d) / "lib.rs", Path(d) / "doc.md"
            sp.write_text(src)
            dp.write_text(doc)
            return c.check(dp, [sp], sp)

    def test_valid(self):
        seeds = "| 1 | `en` | Hi |\n| 1 | `es` | Hi |\n"
        self.assertEqual(self.run_check(seed_src('        (1, "Hi"),'), doc_text(seeds=seeds)), [])

    def test_duplicate_enum_anchor_with_conflicting_first_table(self):
        tables = (
            "<!-- check-error-codes: enum=E file=lib.rs -->\n\n| 1 | `Wrong` |\n\n"
            "<!-- check-error-codes: enum=E file=lib.rs -->\n\n| 1 | `A` |\n"
        )
        problems = self.run_check(ENUM_SRC, doc_text(tables))
        self.assertTrue(any("duplicate enum anchor" in p and "line 1" in p and ":5:" in p for p in problems), problems)

    def test_duplicate_seed_keys_in_source_and_doc(self):
        seeds = "| 1 | `en` | A |\n| 1 | `en` | B |\n"
        problems = self.run_check(seed_src('        (1, "A"),\n        (1, "B"),'), doc_text(seeds=seeds))
        self.assertTrue(any("duplicate seeded message key (1, 'en')" in p and ".rs:" in p for p in problems))
        self.assertTrue(any("doc.md:" in p and "duplicate seeded message key" in p for p in problems))

    def test_escapes_decoded(self):
        seeds = '| 1 | `en` | say "hi"\\ |\n| 1 | `es` | say "hi"\\ |\n'
        src = seed_src(r'        (1, "say \"hi\"\\"),')
        self.assertEqual(self.run_check(src, doc_text(seeds=seeds)), [])

    def test_unsupported_escape_rejected(self):
        problems = self.run_check(seed_src(r'        (1, "bad \q"),'), doc_text(seeds=""))
        self.assertEqual(problems, [])  # no seed anchor in doc: seeds not checked
        seeds = "| 1 | `en` | x |\n"
        problems = self.run_check(seed_src(r'        (1, "bad \q"),'), doc_text(seeds=seeds))
        self.assertTrue(any("unsupported escape" in p for p in problems))

    def test_raw_string_rejected(self):
        problems = self.run_check(seed_src('        (1, r#"raw"#),'), doc_text(seeds="| 1 | `en` | raw |\n"))
        self.assertTrue(any("raw string" in p for p in problems))

    def test_function_boundary(self):
        text = seed_src('        (1, "A"), // (2, "ignored")\n        /* (3, "x") */', "/// next\npub fn other() { let d = [(9, \"Z\")]; }\n")
        body = c.function_body(text, "initialize_error_messages")[1]
        self.assertIn('(1, "A")', body)
        self.assertNotIn("(9", body)
        self.assertIn('let s = "}";', body)

    def test_comment_like_text_inside_quoted_seed_preserved(self):
        src = seed_src(
            '        (1, "See https://example.com /* keep */"),\n'
            '        // (2, "commented out line")\n'
            '        /* (3, "commented out block") */\n'
            r'        (4, "escaped \" // still kept"),'
        )
        enum_src = src.replace("    A = 1,", "    A = 1,\n    D = 4,")
        tables = (
            "<!-- check-error-codes: enum=E file=lib.rs -->\n\n| Code | Variant |\n|--|--|\n"
            "| 1 | `A` |\n| 4 | `D` |\n"
        )
        seeds = (
            "| 1 | `en` | See https://example.com /* keep */ |\n"
            "| 1 | `es` | See https://example.com /* keep */ |\n"
            '| 4 | `en` | escaped " // still kept |\n'
            '| 4 | `es` | escaped " // still kept |\n'
        )
        self.assertEqual(self.run_check(enum_src, doc_text(tables, seeds)), [])

    def test_comment_stripping_preserves_error_line_offsets(self):
        src = seed_src(
            '        (1, "https://example.com"),\n'
            '        /* multiline\n'
            '           comment */\n'
            r'        (1, "bad \q"),'
        )
        expected_line = next(
            idx for idx, line in enumerate(src.splitlines(), 1) if r"\q" in line
        )
        problems = self.run_check(src, doc_text(seeds="| 1 | `en` | x |\n"))
        self.assertTrue(
            any(f"lib.rs:{expected_line}:" in p and "unsupported escape" in p for p in problems),
            problems,
        )

    def test_cli_missing_doc_and_source_report_clean_errors(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            sp = d / "lib.rs"
            dp = d / "doc.md"
            sp.write_text(ENUM_SRC)
            dp.write_text(doc_text())

            missing_doc = d / "missing.md"
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc = c.main(["--doc", str(missing_doc), "--source", str(sp)])
            self.assertEqual(rc, 1)
            self.assertIn(f"error: {missing_doc}:", err.getvalue())
            self.assertNotIn("Traceback", err.getvalue())

            missing_src = d / "missing.rs"
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                rc = c.main(["--doc", str(dp), "--source", str(missing_src)])
            self.assertEqual(rc, 1)
            self.assertIn(f"error: {missing_src}:", err.getvalue())
            self.assertNotIn("Traceback", err.getvalue())

            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = c.main(["--doc", str(dp), "--source", str(sp)])
            self.assertEqual(rc, 0)
            self.assertIn("matches", out.getvalue())


if __name__ == "__main__":
    unittest.main()
