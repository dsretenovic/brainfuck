"""Run with python3 tests/benchmarks/test_run.py."""

import csv
import io
import signal
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import chart
import run


class RosterTests(unittest.TestCase):
    def test_all_versions_and_only_the_seven_regular_competitors(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "releases").mkdir()
            for name in ["turbofuck-2.10.0", "turbofuck-2.1.0", "turbofuck-1.2.0", "turbofuck-experimental"]:
                (root / "releases" / name).touch()

            def version(args, text):
                binary, flag = args
                self.assertEqual(flag, "--version")
                return binary.name.replace("-", " ") + "\n"

            with patch.object(subprocess, "check_output", version):
                commands = run.commands_for(root)
            self.assertEqual(list(commands), [
                "turbofuck", "turbofuck-1.0.0", "turbofuck-1.0.1", "turbofuck-1.1.0", "turbofuck-1.2.0",
                "turbofuck-2.1.0", "turbofuck-2.10.0",
                "naive-c", "tritium", "bropt", "brust", "bfrs", "rbf", "bfit", "mdl",
            ])
            self.assertEqual(commands["tritium"], [root / "tritium/tritium/bfi", "-r", "-b", "-z"])
            self.assertEqual(commands["bfrs"], [root / "maneren/target/release/bfrs", "-m", "65536"])
            self.assertEqual(commands["rbf"], [root / "slerpyyy/target/release/rbf"])

    def test_rejects_mislabeled_baseline(self):
        with patch.object(subprocess, "check_output", return_value="turbofuck 1.0.1\n"):
            with self.assertRaisesRegex(RuntimeError, "turbofuck-1.0.0 reported"):
                run.commands_for(Path("."))

    def test_naive_c_arguments_follow_the_program(self):
        with patch.object(subprocess, "run") as execute:
            execute.return_value = subprocess.CompletedProcess([], 0, b"OK", b"")
            _, output = run.measure("naive-c", ["naive"], Path("test.b"), b"123")
        self.assertEqual(execute.call_args.args[0], ["naive", Path("test.b"), "0", "10000000"])
        self.assertEqual(execute.call_args.kwargs["input"], b"123")
        self.assertEqual(output, b"OK")


class OutputTests(unittest.TestCase):
    names = ("turbofuck", run.REFERENCE, "turbofuck-1.1.0", "naive-c", *run.COMPETITORS)

    def compare(self, program="Long.b", **overrides):
        outputs = dict.fromkeys(self.names, b"\xca")
        outputs.update(overrides)
        samples = io.StringIO()

        def measure(name, command, program, data):
            output = outputs[name]
            if isinstance(output, Exception):
                raise output
            return 1_000_000, output

        with patch.object(run, "measure", measure), redirect_stderr(io.StringIO()):
            row = run.compare(Path(program), outputs, 1, csv.writer(samples))
        samples.seek(0)
        statuses = {}
        for _, name, status, sample in csv.reader(samples):
            statuses[name] = status
            self.assertEqual(sample, "" if status == "crash" else "1000000")
        return row, statuses

    def test_long_counts_both_encodings_and_keeps_raw_comparison(self):
        row, statuses = self.compare(bropt=b"\xc3\x8a", brust=b"\xc3\x8a", mdl=b"\xc3\x8a")
        self.assertEqual(row, dict.fromkeys(self.names, 0.001))
        expected = dict.fromkeys(self.names, "match")
        expected.update(bropt="different", brust="different", mdl="different")
        self.assertEqual(statuses, expected)
        self.assertIsNotNone(self.compare()[0])

    def test_other_differences_exclude_the_program(self):
        self.assertIsNone(self.compare("Life.b", bropt=b"\xc3\x8a")[0])
        self.assertIsNone(self.compare(rbf=b"\xc3\x8a")[0])
        self.assertIsNone(self.compare(bfit=b"\xc3\x8a")[0])
        self.assertIsNone(self.compare(bropt=b"\xc3\x8a", brust=b"\xc3\x8a\n")[0])

    def test_candidate_and_baselines_must_preserve_the_expected_byte(self):
        for name in ("turbofuck", "turbofuck-1.1.0", "naive-c"):
            with self.subTest(name=name), self.assertRaisesRegex(RuntimeError, "output changed"):
                self.compare(**{name: b"\xc3\x8a"})
        with self.assertRaisesRegex(RuntimeError, "Unexpected baseline"):
            self.compare(**{run.REFERENCE: b"\xcb", "turbofuck": b"\xcb"})

    def test_crashes_are_wins_without_timing_samples(self):
        row, statuses = self.compare(
            bfit=subprocess.CalledProcessError(-signal.SIGSEGV, "bfit"),
            mdl=subprocess.CalledProcessError(101, "mdl", stderr=b"thread 'main' panicked"),
        )
        for name in ("bfit", "mdl"):
            self.assertEqual(statuses[name], "crash")
            self.assertIsNone(row[name])
        self.assertEqual(row["turbofuck"], 0.001)
        output = io.StringIO()
        with redirect_stderr(output):
            run.summarize([row], self.names, 1)
        self.assertIn("bfit  incomplete  0/1 fastest  turbofuck wins 1/1 (0 faster, 1 by crash)", output.getvalue())

    def test_failures_are_not_automatic_wins(self):
        for name, code in (("turbofuck", -signal.SIGSEGV), ("naive-c", -signal.SIGABRT),
                           ("bropt", 2), ("bropt", -signal.SIGTERM), ("bropt", 101)):
            with self.subTest(name=name, code=code), self.assertRaises(subprocess.CalledProcessError):
                self.compare(**{name: subprocess.CalledProcessError(code, name)})
        with self.assertRaises(subprocess.TimeoutExpired):
            self.compare(bropt=subprocess.TimeoutExpired("bropt", 120))

    def test_candidate_must_still_pass_when_the_competitor_crashes(self):
        with self.assertRaisesRegex(RuntimeError, "turbofuck output changed"):
            self.compare(turbofuck=b"", bropt=subprocess.CalledProcessError(-signal.SIGSEGV, "bropt"))

    def test_historical_binaries_do_not_compete_for_first_place(self):
        row = {"turbofuck": 2, run.REFERENCE: 1, "naive-c": 1, "bropt": 3}
        output = io.StringIO()
        with redirect_stderr(output):
            run.summarize([row], row, 1)
        self.assertIn("turbofuck  2.0000s  1/1 fastest", output.getvalue())
        self.assertIn("bropt  3.0000s  0/1 fastest  turbofuck wins 1/1", output.getvalue())
        self.assertIn("naive-c  1.0000s  turbofuck wins 0/1", output.getvalue())


class ChartTests(unittest.TestCase):
    def test_the_charts_match_the_results(self):
        for path, drawing in chart.charts().items():
            self.assertEqual(path.read_text(encoding="utf-8"), drawing, f"run chart.py to redraw {path.name}")


if __name__ == "__main__":
    unittest.main()
