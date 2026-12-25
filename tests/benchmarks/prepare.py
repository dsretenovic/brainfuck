"""Fetch upstream programs and reproduce the exact benchmark inputs."""

import argparse
import csv
import hashlib
import random
import subprocess
import tempfile
from pathlib import Path

from run import HERE, NON_JIT, cases, source_key

with (HERE / "sources.csv").open(newline="") as file:
    SOURCES = {r["key"]: (r["project"], r["revision"]) for r in csv.DictReader(file)}


def source_url(source):
    key, path = source.split("/", 1)
    project, revision = SOURCES[key]
    if revision:
        return f"https://github.com/{project}/blob/{revision}/{path}"
    return project + path


def generated_inputs():
    """Reproduce the seeded text and sorts used in the original wider survey."""
    rng = random.Random(1)
    words = "the quick brown fox jumps over the lazy dog while seven wizards mix a potion of vexing jars".split()

    def word():
        return rng.choice(words).capitalize() if rng.random() < .2 else rng.choice(words)

    def text(lines):
        return "".join(" ".join(word() for _ in range(9)) + "\n" for _ in range(lines)).encode()

    def letters(length):
        alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
        return bytes(rng.choice(alphabet) for _ in range(length))

    passage = text(2000)
    life = b"be\ncf\ndd\nde\ndf\n" + b"\n" * 60 + b"q\n"
    return {
        "text": passage,
        "rdebath-txtbf": passage[:3000],
        "fabian-asciiart": passage[:2000],
        "cristofani-bsort": letters(800),
        "cristofani-isort": letters(800),
        "cristofani-qsort": letters(1000),
        "cristofani-linesort": text(60),
        "fabian-insertionsort": letters(300),
        "cristofani-chessboard": b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n",
        "cristofani-life": life,
        "sange-gameoflife": life,
        "cristofani-tictactoe": b"5\n3\n8\n9\n2\n4\n6\n7\n",
        "cristofani-xmastree": b"60\n",
        "3c1u-factor": b"1234567890123\n",
        "sange-196": b"89\n",
        "sange-196-commented": b"89\n",
        "sange-numwarp": b"0123456789\n",
        "fabian-abc": b"a" * 20 + b"b" * 20 + b"c" * 20 + b"\n",
        "fabian-order": b"1\n2\n3\n",
        "rdebath-PIdigits": b"400\n",
        "rdebath-Prime-orig": b"250\n",
    }


def download(url, path):
    print(f"Fetching {url}", flush=True)
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        target = Path(tmp) / "download"
        subprocess.run(["curl", "-fsSL", "--retry", "3", "--max-time", "90", url, "-o", target], check=True)
        target.rename(path)


def archive(root, key):
    project, revision = SOURCES[key]
    target = root / key
    if target.exists():
        if (target / ".revision").read_text().strip() != revision:
            raise ValueError(f"Wrong revision in {target}. Use a fresh directory.")
        return
    with tempfile.TemporaryDirectory(dir=root) as tmp:
        path = Path(tmp) / "source.tar.gz"
        download(f"https://codeload.github.com/{project}/tar.gz/{revision}", path)
        dest = Path(tmp) / "source"
        dest.mkdir()
        subprocess.run(["tar", "-xzf", path, "--strip-components=1", "-C", dest], check=True)
        (dest / ".revision").write_text(revision + "\n")
        dest.rename(target)


def prepare(root, suites, interpreters=False):
    sources = root / "sources"
    sources.mkdir(parents=True, exist_ok=True)
    generated = generated_inputs()

    def read(source):
        if not source:
            return b""
        if source.startswith("generated:"):
            return generated[source.split(":", 1)[1]]
        if source.startswith("code:"):
            data = read(source.split(":", 1)[1])
            return bytes(b for b in data if b in b"+-<>.,[]") + b"!"
        key = source.split("/", 1)[0]
        path = sources / source
        if SOURCES[key][1]:
            archive(sources, key)
        elif not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            download(source_url(source), path)
        return path.read_bytes()

    for suite in suites:
        dest = root / suite
        dest.mkdir(exist_ok=True)
        rows = cases(suite)
        for row in rows:
            for field, suffix, digest in (("source", ".b", "program_sha256"), ("stdin", ".in", "stdin_sha256")):
                data = read(row[field])
                if hashlib.sha256(data).hexdigest() != row[digest]:
                    raise ValueError(f"Checksum mismatch for {row['program']}{suffix} from {row[field]}")
                (dest / (row["program"] + suffix)).write_bytes(data)
        print(f"Verified {len(rows)} programs and inputs in {dest}")
    if interpreters:
        for key in NON_JIT:
            if key != "turbofuck":
                archive(sources, source_key(key))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--extended", action="store_true", help="also fetch the heavy and short suites")
    parser.add_argument("--interpreters", action="store_true", help="also fetch every non-JIT rival")
    args = parser.parse_args()
    prepare(args.directory, ["standard", "heavy", "short"] if args.extended else ["standard"], args.interpreters)
