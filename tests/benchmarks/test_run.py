"""Offline checks for the benchmark inputs, runner and published report."""

import csv
import hashlib
import io
import signal
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import prepare
import report
import run


def digest(data):
    return hashlib.sha256(data).hexdigest()


class CatalogTests(unittest.TestCase):
    def test_manifest_and_sources(self):
        seen = set()
        generated = prepare.generated_inputs()
        for suite, count in [("standard", 15), ("heavy", 36), ("short", 132)]:
            rows = run.cases(suite)
            self.assertEqual(len(rows), count)
            for row in rows:
                name = row["program"]
                self.assertNotIn(name, seen)
                seen.add(name)
                self.assertTrue(prepare.source_url(row["source"]).startswith("https://"))
                for key in ("program_sha256", "stdin_sha256", "stdout_sha256"):
                    self.assertRegex(row[key], r"^[0-9a-f]{64}$")
                stdin = row["stdin"]
                if not stdin:
                    self.assertEqual(row["stdin_sha256"], digest(b""))
                elif stdin.startswith("generated:"):
                    self.assertEqual(row["stdin_sha256"], digest(generated[stdin.split(":")[1]]))
                else:
                    self.assertTrue(prepare.source_url(stdin.removeprefix("code:")).startswith("https://"))
                if row.get("cap"):
                    self.assertEqual(suite, "heavy")
                    self.assertGreater(int(row["cap"]), 0)
                    self.assertFalse(stdin)

    def test_go2bf_is_standard(self):
        programs = {row["program"]: row for row in run.cases("standard")}
        for name in ("fib", "binary_tree", "mandelbrot"):
            row = programs["go2bf-" + name]
            self.assertEqual(row["source"], f"bffsree/comparison/programs/{name}.b")
            self.assertFalse(row["stdin"])
        self.assertEqual(programs["go2bf-fib"]["stdout_sha256"], digest(b"121393\n"))
        self.assertEqual(programs["go2bf-binary_tree"]["stdout_sha256"], digest(b"3264000\n"))
        self.assertNotEqual(programs["go2bf-mandelbrot"]["program_sha256"], programs["Mandelbrot"]["program_sha256"])

    def test_refuse_changed_file(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.b"
            path.write_bytes(b"+")
            self.assertEqual(run.checked(path, digest(b"+")), b"+")
            with self.assertRaises(ValueError):
                run.checked(path, digest(b"-"))


class RosterTests(unittest.TestCase):
    def test_non_jit_commands(self):
        commands = run.commands_for(Path("."))
        self.assertEqual(list(commands), [
            "turbofuck", "bffsree", "bf-cpp", "bf2run", "bfi", "brainforked", "tritium",
            "bropt", "brust", "bfrs", "rbf", "bfit", "mdl",
        ])
        self.assertEqual(commands["tritium"], [Path("bin/tritium"), "-r", "-b", "-z"])
        self.assertEqual(commands["bf2run"][1:], ["-b"])
        self.assertEqual(commands["bfrs"][1:], ["-m", "65536"])
        self.assertEqual(prepare.SOURCES["rbf"][0], "slerpyyy/rbf")

    def test_optional_baselines_are_version_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "releases").mkdir()
            (root / "releases/turbofuck-2.0.0").touch()
            with patch.object(subprocess, "check_output", return_value="turbofuck 2.0.0\n"):
                commands = run.commands_for(root, True)
                self.assertIn("turbofuck-2.0.0", commands)
                self.assertIn("naive-c", commands)
            with patch.object(subprocess, "check_output", return_value="turbofuck 1.0.0\n"):
                with self.assertRaisesRegex(ValueError, "turbofuck-2.0.0 reported"):
                    run.commands_for(root, True)


class OutputTests(unittest.TestCase):
    def measure(self, name="tritium", output=b"\xca", code=0, stderr=b""):
        result = subprocess.CompletedProcess([], code, output, stderr)
        with patch.object(subprocess, "run", return_value=result) as execute:
            status, _ = run.measure(name, [name], Path("Long.b"), b"123", digest(b"\xca"))
            if name == "naive-c":
                self.assertEqual(execute.call_args.args[0], [name, Path("Long.b"), "0", "10000000"])
                self.assertEqual(execute.call_args.kwargs["input"], b"123")
            return status

    def test_require_the_exact_byte_except_for_the_bfrs_timer(self):
        self.assertEqual(self.measure("naive-c"), "match")
        self.assertEqual(self.measure("bropt", b"\xc3\x8a"), "different")
        self.assertEqual(self.measure("bfrs", b"\xca\nExecuted in 1.25ms\n"), "match")
        self.assertEqual(self.measure("bfrs", b"\xca\nExecuted in 1.25ms\nextra"), "different")
        self.assertEqual(self.measure("tritium", b"\xca\nExecuted in 1.25ms\n"), "different")

    def test_distinguish_failures(self):
        self.assertEqual(self.measure(code=-signal.SIGSEGV), "crash")
        self.assertEqual(self.measure(code=101, stderr=b"panicked"), "crash")
        self.assertEqual(self.measure(code=2), "error")
        self.assertEqual(self.measure(stderr=b"warning"), "stderr")
        with patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("bf", 10)):
            self.assertEqual(run.measure("bfi", ["bf"], Path("test.b"), b"", ""), ("timeout", None))

    def test_output_limit(self):
        script = "import time; print('12345', flush=True); time.sleep(15)"
        status, _, data = run.read_prefix([sys.executable, "-c", script], 3)
        self.assertEqual((status, data), ("match", b"123"))
        status, _, _ = run.read_prefix([sys.executable, "-c", "print('x')"], 3)
        self.assertEqual(status, "different")

    def compare(self, measurements):
        with patch.object(run, "measure", side_effect=measurements) as measure, redirect_stderr(io.StringIO()):
            rows = list(run.compare(Path("test.b"), b"", "", {"turbofuck": [], "rbf": []}, 2))
            return rows, [call.args[0] for call in measure.call_args_list]

    def test_rotate_after_warmup_and_drop_failed_rival_samples(self):
        rows, order = self.compare([("match", 99), ("match", 99), ("match", 1), ("match", 2),
                                    ("match", 3), ("different", None)])
        self.assertEqual(order, ["turbofuck", "rbf", "rbf", "turbofuck", "turbofuck", "rbf"])
        self.assertEqual(rows, [["test", "turbofuck", "match", 2, 3], ["test", "rbf", "different", "", ""]])

    def test_candidate_must_succeed_even_if_rival_crashes(self):
        with self.assertRaisesRegex(RuntimeError, "turbofuck failed"):
            self.compare([("match", 1), ("crash", None), ("different", None)])


class ReportTests(unittest.TestCase):
    def test_all_generated_outputs_are_current(self):
        for path, content in report.outputs().items():
            if path.suffix == ".svg":
                ET.fromstring(content)
            self.assertEqual(path.read_text(encoding="utf-8"), content, f"run report.py to refresh {path.name}")

    def test_choose_rival_per_row_and_ignore_failures(self):
        rows = report.best_rivals({
            "A": {"turbofuck": 2.0, "tritium": 1.0, "bropt": "crash"},
            "B": {"turbofuck": 1.0, "tritium": 3.0, "bropt": 2.0},
        })
        self.assertEqual(rows, [("A", 2.0, "tritium", 1.0), ("B", 1.0, "bropt", 2.0)])

    def test_reject_incomplete_or_mixed_runs(self):
        with (run.HERE / "results.csv").open(newline="", encoding="utf-8") as file:
            rows = list(csv.DictReader(file))
        changes = [{"mode": "JIT"}, {"suite_sha256": ""}, {"host": "other"}, {"revision": "a" * 40},
                   {"output": "different"}, {"ns1": "0"}, {"interpreter": "unknown"}]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "invalid.csv"
            for variant in [rows[1:], rows + rows[:1], *[[{**rows[0], **change}, *rows[1:]] for change in changes]]:
                with path.open("w", newline="", encoding="utf-8") as file:
                    writer = csv.DictWriter(file, fieldnames=rows[0].keys())
                    writer.writeheader()
                    writer.writerows(variant)
                with self.assertRaises(ValueError):
                    report.read_results(path)


if __name__ == "__main__":
    unittest.main()
