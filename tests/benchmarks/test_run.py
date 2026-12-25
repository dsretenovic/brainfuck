"""Run with python3 tests/benchmarks/test_run.py."""

import csv
import io
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import run


class OutputTests(unittest.TestCase):
    names = ("baseline", "bfi", "bropt", "brust", "bfrs", "rbf")

    def compare(self, program="Long.b", **overrides):
        outputs = dict.fromkeys(self.names, b"\xca")
        outputs.update(overrides)
        samples = io.StringIO()

        def measure(name, command, program, data):
            return 1_000_000, outputs[name]

        with patch.object(run, "measure", measure), redirect_stderr(io.StringIO()):
            row = run.compare(Path(program), outputs, 1, csv.writer(samples))
        samples.seek(0)
        statuses = {name: status for _, name, status, _ in csv.reader(samples)}
        return row, statuses

    def test_long_counts_both_encodings_and_keeps_raw_comparison(self):
        row, statuses = self.compare(bropt=b"\xc3\x8a", brust=b"\xc3\x8a")
        self.assertEqual(row, dict.fromkeys(self.names, 0.001))
        expected = dict.fromkeys(self.names, "match")
        expected.update(bropt="different", brust="different")
        self.assertEqual(statuses, expected)
        self.assertIsNotNone(self.compare()[0])

    def test_other_differences_exclude_the_program(self):
        self.assertIsNone(self.compare("Life.b", bropt=b"\xc3\x8a")[0])
        self.assertIsNone(self.compare(rbf=b"\xc3\x8a")[0])
        self.assertIsNone(self.compare(bropt=b"\xc3\x8a", brust=b"\xc3\x8a\n")[0])

    def test_bfi_must_preserve_the_expected_byte(self):
        with self.assertRaisesRegex(RuntimeError, "bfi output changed"):
            self.compare(bfi=b"\xc3\x8a")
        with self.assertRaisesRegex(RuntimeError, "Unexpected baseline"):
            self.compare(baseline=b"\xcb", bfi=b"\xcb")


if __name__ == "__main__":
    unittest.main()
