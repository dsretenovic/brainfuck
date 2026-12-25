"""Measure a non-JIT suite, one fresh process at a time."""

import argparse
import csv
import datetime
import hashlib
import json
import re
import selectors
import statistics
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Explicit interpreter-only builds. Do not add JIT commands to this roster.
NON_JIT = {
    "turbofuck": [],
    "bffsree": [],
    "bf-cpp": [],
    "bf2run": ["-b"],
    "bfi": [],
    "brainforked": [],
    "tritium": ["-r", "-b", "-z"],
    "bropt": [],
    "brust": [],
    "bfrs": ["-m", "65536"],
    "rbf": [],
    "bfit": [],
    "mdl": [],
}
TIMEOUT = 10


def cases(suite):
    manifest = "standard.csv" if suite == "standard" else "extended.csv"
    with (HERE / manifest).open(newline="") as file:
        return [row for row in csv.DictReader(file) if row.get("suite", "standard") == suite]


def suite_digest(suite):
    """Changing a workload, command or upstream revision invalidates old rankings."""
    rows = cases(suite)
    keys = {row["source"].split("/", 1)[0] for row in rows}
    keys.update(source_key(k) for k in NON_JIT if k != "turbofuck")
    with (HERE / "sources.csv").open(newline="") as file:
        pins = [row for row in csv.DictReader(file) if row["key"] in keys]
    spec = [rows, list(NON_JIT.items()), pins, TIMEOUT]
    return hashlib.sha256(json.dumps(spec, sort_keys=True).encode()).hexdigest()


def source_key(engine):
    return "rdebath" if engine in ("bf2run", "tritium") else engine


def checked(path, digest):
    data = path.read_bytes() if path else b""
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Unexpected content in {path}")
    return data


def read_prefix(args, cap):
    """Time an endless program up to a fixed number of bytes. All use empty input."""
    start = time.perf_counter_ns()
    deadline = time.monotonic() + TIMEOUT
    with subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, bufsize=0) as process:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(process.stdout, selectors.EVENT_READ)
                selector.register(process.stderr, selectors.EVENT_READ)
                data = bytearray()
                while len(data) < cap:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0 or not (events := selector.select(remaining)):
                        raise subprocess.TimeoutExpired(args, TIMEOUT)
                    for key, _ in events:
                        if key.fileobj is process.stderr:
                            if process.stderr.read(1):
                                return "stderr", None, None
                            selector.unregister(process.stderr)
                            continue
                        chunk = process.stdout.read(cap - len(data))
                        if not chunk:
                            return "different", None, None
                        data.extend(chunk)
                return "match", time.perf_counter_ns() - start, data
        finally:
            process.kill()


def measure(name, command, program, data, expected, cap=None):
    args = [*command, program]
    if name == "naive-c":
        args.extend(["0", "10000000"])
    try:
        if cap:
            if data:
                raise ValueError("Prefix measurements require empty stdin")
            status, elapsed, output = read_prefix(args, cap)
            if status != "match":
                return status, None
        else:
            timeout = TIMEOUT if name in NON_JIT else 120
            start = time.perf_counter_ns()
            result = subprocess.run(args, input=data, capture_output=True, timeout=timeout)
            elapsed = time.perf_counter_ns() - start
            if result.returncode:
                crash = result.returncode < 0 or b"panicked" in result.stderr
                return ("crash" if crash else "error"), None
            if result.stderr:
                return "stderr", None
            output = result.stdout
    except subprocess.TimeoutExpired:
        return "timeout", None
    if name == "bfrs" and not cap:
        # Maneren's CLI always appends its own elapsed time.
        output, count = re.subn(rb"\nExecuted in [0-9.]+(?:s|ms|\xc2\xb5s|ns)\n\Z", b"", output)
        if count != 1:
            return "different", None
    if hashlib.sha256(output).hexdigest() != expected:
        return "different", None
    return "match", elapsed


def compare(program, data, expected, commands, rounds, cap=None):
    samples = {name: [] for name in commands}
    failures = {}
    order = list(commands)
    for turn in range(rounds + 1):
        for name in order:
            if name in failures:
                continue
            status, elapsed = measure(name, commands[name], program, data, expected, cap)
            if status != "match":
                if name not in NON_JIT or name == "turbofuck":
                    raise RuntimeError(f"{name} failed on {program.name} ({status})")
                print(f"  {name} on {program.name} ({status})", file=sys.stderr)
                failures[name] = status
            elif turn:
                samples[name].append(elapsed)
        order = order[1:] + order[:1]
    for name in commands:
        if name in failures:
            yield [program.stem, name, failures[name], *([""] * rounds)]
        else:
            yield [program.stem, name, "match", *samples[name]]


def commands_for(root, baselines=False):
    commands = {name: [root / "bin" / name, *flags] for name, flags in NON_JIT.items()}
    if baselines:
        commands["naive-c"] = [root / "bin/naive-c"]
        for path in sorted((root / "releases").glob("turbofuck-*")):
            if not re.fullmatch(r"turbofuck-\d+\.\d+\.\d+", path.name):
                continue
            reported = subprocess.check_output([path, "--version"], text=True).strip()
            if reported.split()[-1:] != [path.name.split("-")[1]]:
                raise ValueError(f"{path} reported {reported!r}")
            commands[path.name] = [path]
    return commands


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory prepared by build.sh")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--suite", choices=["standard", "heavy", "short"], default="standard")
    parser.add_argument("--verify", nargs="?", const="", metavar="BINARY",
                        help="check a turbofuck binary once per program without timing rivals")
    parser.add_argument("--host", help="processor and operating system")
    parser.add_argument("--baselines", action="store_true", help="also time naive-c and older releases")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    root = args.directory.resolve()
    verify = args.verify is not None
    if verify and args.baselines:
        parser.error("--verify and --baselines cannot be combined")
    if not verify and not args.host:
        parser.error("supply --host with the processor and operating system")
    if verify:
        binary = Path(args.verify).resolve() if args.verify else root / "bin/turbofuck"
        commands = {"turbofuck": [binary]}
    else:
        revision = (root / "revision").read_text().strip()
        commands = commands_for(root, args.baselines)
    for command in commands.values():
        if not command[0].is_file():
            parser.error(f"missing benchmark binary: {command[0]}")
    if not verify:
        digest = suite_digest(args.suite)
        date = datetime.date.today().isoformat()
        writer = csv.writer(sys.stdout, lineterminator="\n")
        writer.writerow(["program", "interpreter", "output", "mode", "revision", "host", "date", "suite_sha256",
                         *(f"ns{i + 1}" for i in range(args.rounds))])
    for row in cases(args.suite):
        program = root / args.suite / (row["program"] + ".b")
        checked(program, row["program_sha256"])
        data = checked(program.with_suffix(".in") if row["stdin"] else None, row["stdin_sha256"])
        print(f"Running {program.stem}", file=sys.stderr)
        rounds = 0 if verify else args.rounds
        cap = int(row.get("cap") or 0)
        for name, engine, status, *samples in compare(program, data, row["stdout_sha256"], commands, rounds, cap):
            if verify:
                continue
            writer.writerow([name, engine, status, "non-JIT", revision, args.host, date, digest, *samples])
            if status == "match":
                print(f"  {engine} {statistics.median(samples)/1e6:.2f} ms", file=sys.stderr)
        sys.stdout.flush()


if __name__ == "__main__":
    main()
