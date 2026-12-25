"""Regenerate the standard results, goals, source catalog and charts together."""

import argparse
import csv
import datetime
import re
import statistics
from pathlib import Path

import chart
from prepare import SOURCES, source_url
from run import HERE, NON_JIT, cases, source_key, suite_digest

REPO = "https://github.com/dsretenovic/turbofuck"
LABELS = {
    "go2bf-binary_tree": "go2bf binary tree",
    "go2bf-fib": "go2bf Fibonacci",
    "go2bf-mandelbrot": "go2bf Mandelbrot",
}
FAILURES = {"crash", "error", "stderr", "different", "timeout"}


def read_results(path):
    """A publishable run must account for every cell in one complete matrix."""
    grid = {case["program"]: {} for case in cases("standard")}
    ranges = {program: {} for program in grid}
    digest = suite_digest("standard")
    metadata = set()
    with path.open(newline="", encoding="utf-8") as file:
        reader = csv.DictReader(file)
        columns = [key for key in reader.fieldnames or [] if key.startswith("ns")]
        if len(columns) < 3 or columns != [f"ns{i+1}" for i in range(len(columns))]:
            raise ValueError("Need at least three consecutive sample columns")
        for row in reader:
            program, engine, status = row["program"], row["interpreter"], row["output"]
            if row["mode"] != "non-JIT" or engine not in NON_JIT or program not in grid:
                raise ValueError(f"Outside the non-JIT standard suite: {program}, {engine}")
            if engine in grid[program]:
                raise ValueError(f"Duplicate result for {program}, {engine}")
            if row["suite_sha256"] != digest:
                raise ValueError("Workloads or competitors have changed since this run")
            metadata.add((row["revision"], row["host"], row["date"]))
            samples = [row[col] for col in columns]
            if status == "match":
                times = [int(value) for value in samples]
                if min(times) <= 0:
                    raise ValueError("Times must be positive")
                grid[program][engine] = statistics.median(times) / 1e6
                ranges[program][engine] = (min(times), max(times))
            elif status in FAILURES and engine != "turbofuck" and not any(samples):
                grid[program][engine] = status
            else:
                raise ValueError(f"Invalid result for {program}, {engine}")
    if len(metadata) != 1:
        raise ValueError("Mixed or missing commits, machines or dates")
    revision, host, date = metadata.pop()
    datetime.date.fromisoformat(date)
    if not re.fullmatch("[0-9a-f]{40}", revision) or not host:
        raise ValueError("Missing benchmark metadata")
    for program, row in grid.items():
        if row.keys() != NON_JIT.keys() or sum(isinstance(t, float) for t in row.values()) < 2:
            raise ValueError(f"Incomplete roster or no valid rival for {program}")
    clear = sum(
        by_engine["turbofuck"][1] < min(low for name, (low, _) in by_engine.items() if name != "turbofuck")
        for by_engine in ranges.values()
    )
    return grid, revision, host, date, len(columns), clear


def best_rivals(grid):
    rows = []
    for program, row in grid.items():
        time, rival = min((t, k) for k, t in row.items() if k != "turbofuck" and isinstance(t, float))
        rows.append((LABELS.get(program, program), row["turbofuck"], rival, time))
    return rows


def matrix(grid, engines):
    def cell(value, fastest):
        if isinstance(value, str):
            return value
        return f"**{value:,.2f}**" if value == fastest else f"{value:,.2f}"

    lines = ["| Program | " + " | ".join(engines) + " |", "| --- |" + " ---: |" * len(engines)]
    for program, row in grid.items():
        fastest = min(t for t in row.values() if isinstance(t, float))
        cells = [cell(row[k], fastest) for k in engines]
        lines.append(f"| {LABELS.get(program, program)} | " + " | ".join(cells) + " |")
    totals = []
    for engine in engines:
        values = [row[engine] for row in grid.values()]
        totals.append(f"{sum(values):,.2f}" if all(isinstance(v, float) for v in values) else "—")
    lines.append("| Total | " + " | ".join(totals) + " |")
    return "\n".join(lines)


def catalog():
    lines = [
        "# Benchmark programs", "",
        "The links open the upstream files. Empty input means immediate EOF. "
        "For programs that run indefinitely, the last column gives the number of output bytes to compare.", "",
        "[Standard](#standard) · [Heavy](#heavy) · [Short](#short) · [How to run](README.md#run-the-benchmarks)",
    ]
    for suite in ("standard", "heavy", "short"):
        rows = cases(suite)
        lines.extend(["", f"## {suite.title()}", "", f"{len(rows)} programs.", "",
                      "| Program | Source | Input | Output limit |", "| --- | --- | --- | ---: |"])
        for row in rows:
            name, src, stdin = row["program"], row["source"], row["stdin"]
            if not stdin:
                label = "Empty"
            elif stdin.startswith("generated:"):
                label = f"[{stdin.split(':')[1]}](prepare.py)"
            elif stdin.startswith("code:"):
                label = f"[Commands + !]({source_url(stdin[5:])})"
            else:
                label = f"[{Path(stdin).name}]({source_url(stdin)})"
            lines.append(f"| {name} | [{Path(src).name}]({source_url(src)}) | {label} | {row.get('cap') or '—'} |")
        lines.extend(["", "[↑ Back to programs](#benchmark-programs)"])
    return "\n".join(lines) + "\n"


def roster():
    lines = ["| Interpreter | Source | Arguments before the file |", "| --- | --- | --- |"]
    for engine, flags in NON_JIT.items():
        if engine == "turbofuck":
            continue
        key = source_key(engine)
        project, commit = SOURCES[key]
        args = "`" + " ".join(flags) + "`" if flags else "None"
        lines.append(f"| {engine} | [{project}](https://github.com/{project}/tree/{commit}) | {args} |")
    return "\n".join(lines)


def replace(content, section, replacement, pad="\n\n"):
    start = f"<!-- {section}:begin -->"
    end = f"<!-- {section}:end -->"
    if content.count(start) != 1 or content.count(end) != 1:
        raise ValueError(f"Expected one {section} section")
    before, after = content.split(start)
    return before + start + pad + replacement + pad + end + after.split(end)[1]


def outputs(results=HERE / "results.csv"):
    grid, revision, host, date, rounds, clear = read_results(results)
    rows = best_rivals(grid)
    wins = sum(ours < rival for _, ours, _, rival in rows)
    total = sum(row[1] for row in rows) / 1000
    count = len(rows)
    commit = f"[`{revision[:7]}`]({REPO}/commit/{revision})"
    summary = (
        f"Among {len(NON_JIT)} non-JIT interpreters, turbofuck {commit} was fastest on "
        f"**{wins} of {count} standard programs**. "
        f"The medians add up to **{total:.2f} seconds**.\n\n"
        f"{host} · {date} · {rounds} timed runs per program after one warm-up"
    )
    files = {HERE / "PROGRAMS.md": catalog()}
    for theme in chart.THEMES:
        files[HERE / f"chart-{theme}.svg"] = chart.draw(rows, revision, host, theme)
    for path, prefix in [(HERE.parent.parent / "README.md", "tests/benchmarks/"), (HERE / "README.md", "")]:
        figure = (
            f'{summary}\n\n<picture>\n'
            f'  <source media="(prefers-color-scheme: dark)" srcset="{prefix}chart-dark.svg">\n'
            f'  <img alt="Non-JIT median times for turbofuck {revision[:7]} and the fastest rival on each '
            f'program. turbofuck led on {wins} of {count}." src="{prefix}chart-light.svg">\n</picture>'
        )
        content = replace(path.read_text(encoding="utf-8"), "benchmark", figure)
        if not prefix:
            content = replace(content, "score", f"**{wins}/{count}** at {commit} on {host}", pad="")
            engines = list(NON_JIT)
            tables = "\n\n".join(matrix(grid, [engines[0], *engines[i:i+6]]) for i in range(1, len(engines), 6))
            matches = sum(isinstance(t, float) for row in grid.values() for t in row.values()) - count
            coverage = (
                f"Rivals produced valid timings in **{matches} of {count * (len(engines) - 1)}** attempts. "
                f"On **{clear} of {count} programs**, turbofuck’s slowest timed run beat every valid "
                "rival’s fastest timed run."
            )
            content = replace(content, "tables", coverage + "\n\n" + tables)
            content = replace(content, "roster", roster())
            content = replace(content, "revision", f"```sh\nrevision={revision}\n```")
        files[path] = content
    return files


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fail if any generated file is stale")
    args = parser.parse_args()
    for path, content in outputs().items():
        if args.check:
            if path.read_text(encoding="utf-8") != content:
                parser.error(f"{path.name} is stale. Run report.py.")
        else:
            path.write_text(content, encoding="utf-8")
