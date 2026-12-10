"""Stdlib tests for the `ecdat` migration shim."""

import contextlib
import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

import ecdat  # noqa: E402


class ShimTests(unittest.TestCase):
    def run_main(self, *args):
        stdout = io.StringIO()
        stderr = io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            status = ecdat.main(list(args))
        return status, stdout.getvalue(), stderr.getvalue()

    def test_exits_two_and_keeps_stdout_empty(self):
        status, stdout, stderr = self.run_main("scan", ".", "--format", "json")
        self.assertEqual(status, 2)
        self.assertEqual(stdout, "")
        self.assertTrue(stderr.startswith("ECDAT is now Orion."))

    def test_notice_names_install_commands_and_features(self):
        _, _, stderr = self.run_main()
        for expected in (
            "pipx install orion-scan",
            "uvx orion-scan",
            "orion tui",
            "flags",
            "https://github.com/profm0r14rty/orion",
        ):
            self.assertIn(expected, stderr)

    def test_notice_is_one_screen(self):
        _, _, stderr = self.run_main()
        self.assertLessEqual(len(stderr.splitlines()), 24)


if __name__ == "__main__":
    unittest.main()
