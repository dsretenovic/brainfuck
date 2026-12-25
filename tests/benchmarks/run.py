"""Compare local release binaries on the programs and inputs from bropt."""

import argparse
import csv
import re
import statistics
import subprocess
import sys
import time
from pathlib import Path


def measure(name, command, program, data):
    start = time.perf_counter_ns()
    result = subprocess.run(
        [*command, program], input=data, capture_output=True, timeout=120, check=True
    )
    elapsed = time.perf_counter_ns() - start
    if result.stderr:
        raise RuntimeError(f"{name} on {program.name}: {result.stderr!r}")
    output = result.stdout
    if name == "bfrs":
        # Maneren's CLI appends its own elapsed time to stdout unconditionally.
        output, count = re.subn(rb"\nExecuted in [0-9.]+(?:s|ms|\xc2\xb5s|ns)\n\Z", b"", output)
        if count != 1:
            raise RuntimeError(f"Missing bfrs timing line on {program.name}")
    return elapsed, output


def compare(program, commands, rounds, writer):
    stdin = program.with_suffix(".in")
    data = stdin.read_bytes() if stdin.exists() else b""
    names = list(commands)
    times = {name: [] for name in names}
    outputs = {}
    for turn in range(rounds + 1):
        for name in names:
            elapsed, output = measure(name, commands[name], program, data)
            if turn == 0:
                outputs[name] = output
            else:
                if output != outputs[name]:
                    raise RuntimeError(f"Unstable output from {name} on {program.name}")
                times[name].append(elapsed)
        names = names[1:] + names[:1]

    reference = outputs["baseline"]
    if outputs["bfi"] != reference:
        raise RuntimeError(f"bfi output changed on {program.name}")
    if program.name == "Long.b" and reference != b"\xca":
        raise RuntimeError(f"Unexpected baseline output on Long.b: {reference[:32]!r}")

    eligible = True
    for name, samples in times.items():
        output = outputs[name]
        status = "match" if output == reference else "different"
        writer.writerow([program.stem, name, status, *samples])
        if output == reference:
            continue
        # Long writes cell value 202 once. These CLIs encode it as U+00CA.
        if program.name == "Long.b" and name in {"bropt", "brust"} and output == b"\xc3\x8a":
            print(f"Long.b: {name} wrote UTF-8 C3 8A for CA (accepted)", file=sys.stderr)
        else:
            print(
                f"Excluding {program.name}: {name} {output[:32]!r} vs {reference[:32]!r}",
                file=sys.stderr,
            )
            eligible = False
    sys.stdout.flush()
    if not eligible:
        return None
    return {name: statistics.median(samples) / 1e9 for name, samples in times.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="source and binary layout in README.md")
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    root = args.directory.resolve()
    commands = {
        "baseline": [root / "baseline"],
        "bfi": [root / "candidate"],
        "bropt": [root / "bropt/target/release/bropt"],
        "brust": [root / "brust/target/release/brust"],
        "bfrs": [root / "maneren/target/release/bfrs", "-m", "65536"],
        "rbf": [root / "slerpyyy/target/release/rbf"],
    }
    programs = sorted((root / "bropt/benches").glob("*.b"))
    if len(programs) != 12:
        parser.error("expected the 12 programs in the pinned bropt suite")
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["program", "interpreter", "output", *(f"ns{i + 1}" for i in range(args.rounds))])
    rows = {}
    for program in programs:
        print(f"Running {program.stem}", file=sys.stderr)
        row = compare(program, commands, args.rounds, writer)
        if row is not None:
            rows[program.stem] = row
    for name in commands:
        total = sum(row[name] for row in rows.values())
        wins = sum(row[name] == min(row.values()) for row in rows.values())
        print(f"{name}  {total:.4f}s  {wins}/{len(rows)} fastest", file=sys.stderr)


if __name__ == "__main__":
    main()
