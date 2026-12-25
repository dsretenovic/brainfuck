"""Compare local release binaries on the programs and inputs from bropt."""

import argparse
import csv
import re
import signal
import statistics
import subprocess
import sys
import time
from pathlib import Path


REFERENCE = "turbofuck-1.0.1"
COMPETITORS = {
    # Its interpreter, with 8-bit cells and 0 at the end of input.
    "tritium": ["tritium/tritium/bfi", "-r", "-b", "-z"],
    "bropt": ["bropt/target/release/bropt"],
    "brust": ["brust/target/release/brust"],
    "bfrs": ["maneren/target/release/bfrs", "-m", "65536"],
    "rbf": ["slerpyyy/target/release/rbf"],
    "bfit": ["exploratory/bfit/target/release/bfit"],
    "mdl": ["exploratory/mdl/target/release/brainfuck-interpreter"],
}


def commands_for(root):
    releases = root / "releases"
    versions = {"1.0.0", "1.0.1", "1.1.0"}
    for path in releases.glob("turbofuck-*"):
        if match := re.fullmatch(r"turbofuck-(\d+\.\d+\.\d+)", path.name):
            versions.add(match[1])

    commands = {"turbofuck": [root / "candidate"]}
    for version in sorted(versions, key=lambda v: tuple(map(int, v.split(".")))):
        name = f"turbofuck-{version}"
        binary = releases / name
        reported = subprocess.check_output([binary, "--version"], text=True).strip()
        if reported.split()[-1:] != [version]:
            raise RuntimeError(f"{binary} reported {reported!r}")
        commands[name] = [binary]
    commands["naive-c"] = [root / "naive-c/naive"]
    for name, (binary, *args) in COMPETITORS.items():
        commands[name] = [root / binary, *args]
    return commands


def crashed(error):
    if error.returncode == 101:
        return b"panicked" in (error.stderr or b"")
    return -error.returncode in {
        signal.SIGABRT, signal.SIGBUS, signal.SIGFPE, signal.SIGILL, signal.SIGSEGV,
    }


def measure(name, command, program, data):
    args = [*command, program]
    if name == "naive-c":
        args.extend(["0", "10000000"])  # EOF and tape size, as in turbofuck.
    start = time.perf_counter_ns()
    result = subprocess.run(args, input=data, capture_output=True, timeout=120, check=True)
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
    crashes = set()
    for turn in range(rounds + 1):
        for name in names:
            if name in crashes:
                continue
            try:
                elapsed, output = measure(name, commands[name], program, data)
            except subprocess.CalledProcessError as error:
                if name not in COMPETITORS or not crashed(error):
                    raise
                print(f"{program.name}: {name} crashed ({error.returncode})", file=sys.stderr)
                crashes.add(name)
                continue
            if turn == 0:
                outputs[name] = output
            else:
                if output != outputs[name]:
                    raise RuntimeError(f"Unstable output from {name} on {program.name}")
                times[name].append(elapsed)
        names = names[1:] + names[:1]

    reference = outputs[REFERENCE]
    if program.name == "Long.b" and reference != b"\xca":
        raise RuntimeError(f"Unexpected baseline output on Long.b: {reference[:32]!r}")
    for name, output in outputs.items():
        if name not in COMPETITORS and output != reference:
            raise RuntimeError(f"{name} output changed on {program.name}")

    eligible = True
    for name, samples in times.items():
        if name in crashes:
            writer.writerow([program.stem, name, "crash"] + [""] * rounds)
            continue
        output = outputs[name]
        status = "match" if output == reference else "different"
        writer.writerow([program.stem, name, status, *samples])
        if output == reference:
            continue
        # Long writes cell value 202 once. These CLIs encode it as U+00CA.
        if program.name == "Long.b" and name in {"bropt", "brust", "mdl"} and output == b"\xc3\x8a":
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
    return {
        name: None if name in crashes else statistics.median(samples) / 1e9
        for name, samples in times.items()
    }


def summarize(rows, commands, count):
    contenders = [name for name in commands if name == "turbofuck" or name in COMPETITORS]
    best = [min(row[name] for name in contenders if row[name] is not None) for row in rows]
    for name in commands:
        complete = [row for row in rows if row[name] is not None]
        total = "incomplete"
        if len(complete) == count:
            total = f"{sum(row[name] for row in complete):.4f}s"
        ranking = ""
        if name in contenders:
            wins = sum(row[name] == fastest for row, fastest in zip(rows, best))
            ranking = f"  {wins}/{len(rows)} fastest"
        if name == "turbofuck":
            print(f"turbofuck  {total}{ranking}", file=sys.stderr)
            continue
        faster = sum(row["turbofuck"] < row[name] for row in complete)
        slower = sum(row["turbofuck"] > row[name] for row in complete)
        crashes = len(rows) - len(complete)
        ties = len(complete) - faster - slower
        print(
            f"{name}  {total}{ranking}  turbofuck wins {faster + crashes}/{count} "
            f"({faster} faster, {crashes} by crash), {slower} slower, {ties} tied, "
            f"{count - len(rows)} excluded",
            file=sys.stderr,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="source and binary layout in README.md")
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    root = args.directory.resolve()
    programs = sorted((root / "bropt/benches").glob("*.b"))
    if len(programs) != 12:
        parser.error("expected the 12 programs in the pinned bropt suite")
    try:
        commands = commands_for(root)
    except (OSError, subprocess.CalledProcessError, RuntimeError) as error:
        parser.error(f"cannot verify the release binaries: {error}")
    for command in commands.values():
        if not command[0].is_file():
            parser.error(f"missing benchmark binary: {command[0]}")
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["program", "interpreter", "output", *(f"ns{i + 1}" for i in range(args.rounds))])
    rows = []
    for program in programs:
        print(f"Running {program.stem}", file=sys.stderr)
        row = compare(program, commands, args.rounds, writer)
        if row is not None:
            rows.append(row)
    summarize(rows, commands, len(programs))


if __name__ == "__main__":
    main()
