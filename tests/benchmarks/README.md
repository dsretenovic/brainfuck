# Rust Brainfuck interpreter benchmarks

**bfi had the lowest total time among the five non-JIT Rust interpreters tested on an Apple M5 Pro.** Across all 12 programs, bfi took 5.54 seconds and bropt took 6.20. The total adds each program's median once, so the slowest programs have the biggest effect.

The ranking depends on the workload. **bropt won 9 of 12 programs**. bfi won Counter, Long and SelfInt. Leaving out Counter puts bropt first at 4.80 seconds versus 5.53 for bfi. These are results for one machine and a suite used during development. Small differences can be timing noise.

Compared with 1.0.1, bfi 1.1.0 produced identical output on **all 12 programs**. The sum of medians fell from 14.84 to 5.54 seconds, a **2.68× speedup**.

## Times in milliseconds

Bold marks the lowest median on each program. Totals use unrounded times.

| Program | bfi 1.1.0 | bfi 1.0.1 | bropt | brust | bfrs | rbf |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Collatz | 989.46 | 1,629.39 | **787.19** | 1,371.65 | 1,790.89 | 2,103.96 |
| Counter | **6.16** | 2,443.71 | 1,395.03 | 2,182.51 | 2,280.25 | 3,668.75 |
| EasyOpt | 33.87 | 35.97 | **28.04** | 28.10 | 48.04 | 32.13 |
| Factor | 1,750.15 | 2,141.73 | **1,032.38** | 1,491.04 | 2,164.28 | 2,195.66 |
| Hanoi | 11.39 | 117.29 | **9.73** | 84.13 | 156.85 | 82.57 |
| Life | 11.83 | 21.88 | **10.55** | 10.82 | 20.72 | 15.78 |
| Long | **24.37** | 695.78 | 30.99 | 441.09 | 749.77 | 562.54 |
| Mandelbrot | 1,355.41 | 2,521.98 | **928.88** | 1,268.73 | 1,724.58 | 1,881.71 |
| Prime8 | 82.79 | 1,914.91 | **57.55** | 1,017.74 | 1,216.99 | 1,056.32 |
| SelfInt | **521.11** | 2,079.83 | 1,461.00 | 1,850.10 | 1,697.04 | 2,869.32 |
| Sudoku | 734.73 | 1,220.42 | **438.40** | 557.21 | 1,079.72 | 819.54 |
| awib-0.4 | 18.46 | 18.56 | **17.39** | 18.85 | 22.41 | 19.80 |
| Total | **5,539.74** | 14,841.45 | 6,197.12 | 10,321.96 | 12,951.55 | 15,308.10 |
| Without Counter | 5,533.57 | 12,397.73 | **4,802.09** | 8,139.45 | 10,671.30 | 11,639.35 |

**Long is included in both totals.** Its only `.` outputs the cell value 202. Both versions of bfi write the single byte `CA`, as do bfrs and rbf. bropt and brust treat 202 as the Unicode character `Ê` (U+00CA) and write the two UTF-8 bytes `C3 8A`.

The [raw samples](results.csv) mark those two outputs as `different` because the bytes differ. Those were the only two encoding differences in this run. See below for how the expanded comparison checks output.

Counter repeatedly revisits a small part of the tape. Once a loop without input or output has run long enough, bfi tries it on a private copy of 24 cells. It can reuse complete iterations that return to the starting cell when all 24 values match again. SelfInt spends much of its time searching for zero cells. bfi can test 16 cells together during these searches. Neither optimization generates native code.

## What was measured

The 25 December 2026 benchmark used [12 programs and their inputs from bropt](https://github.com/void-hoge/bropt/tree/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches) on an Apple M5 Pro with 48 GiB of RAM, macOS 27.3.1 and Rust 1.100.0 for Arm64. The comparison covers four other optimizing Rust interpreters with command-line interfaces. The bfi 1.1.0 column was measured on that release's code just before its version number changed from 1.0.1. A tool that generates native code at runtime, such as [lukad/rbf](https://github.com/lukad/rbf), is in a different category. Here `rbf` means [slerpyyy/rbf](https://github.com/slerpyyy/rbf).

Each number is the median wall time for five new processes after one warm-up. [The runner](run.py) rotates the execution order on each pass. Timing includes startup, parsing, execution and collecting the output through a pipe. Building the binaries and comparing bytes happen outside the timer. Each tool uses its release profile, 8-bit cells and its default optimizations. [bropt](https://github.com/void-hoge/bropt) runs in its default mode, with the optional safety checks off. [Maneren's bfrs](https://github.com/Maneren/brainfuck-rs) gets 65,536 cells instead of its default 256. The runner removes its mandatory timing line before comparing output.

Every process in that comparison exited successfully and repeated its warm-up output. The new bfi also matched [bfi 1.0.1](https://github.com/dsretenovic/brainfuck/releases/tag/v1.0.1) byte for byte. Agreement checks that the tools did comparable work. It cannot prove that a shared answer is correct. The engine tests separately compare bfi with a simple interpreter on random programs.

## Regular comparisons

The table above preserves the original five-interpreter run. New runs compare the development build against six non-JIT Rust interpreters. The executable names `bfrs` and `rbf` refer specifically to Maneren's and slerpyyy's projects.

| CSV name | Project | Executable |
| --- | --- | --- |
| bropt | [void-hoge/bropt](https://github.com/void-hoge/bropt) | bropt |
| brust | [void-hoge/brust](https://github.com/void-hoge/brust) | brust |
| bfrs | [Maneren/brainfuck-rs](https://github.com/Maneren/brainfuck-rs) | bfrs |
| rbf | [slerpyyy/rbf](https://github.com/slerpyyy/rbf) | rbf |
| bfit | [64/bfit](https://github.com/64/bfit) | bfit |
| mdl | [MDLC01/brainfuck-interpreter](https://github.com/MDLC01/brainfuck-interpreter) | brainfuck-interpreter |

The runner also compares the candidate with bfi 1.0.0, 1.0.1, 1.1.0 and every additional `releases/bfi-X.Y.Z` binary in the benchmark directory. It checks each version before timing. The [naive C baseline](naive.c) precomputes bracket jumps and executes individual commands with the same EOF value and tape size as bfi. Historical releases and C get their own comparisons and stay out of the first-place count.

The candidate and baselines must match bfi 1.0.1 byte for byte. On `Long.b` they must write `CA`. Only bropt, brust and mdl may also write `C3 8A` on that program. The CSV retains the raw `different` label. Other output disagreements exclude the program. A crash by an external interpreter counts as a head-to-head win for bfi when bfi completes and passes the output checks. The CSV records `crash` with blank times, and the interpreter gets no suite total. Ordinary command errors, timeouts and failures of bfi or a baseline stop the run.

## Run the benchmarks

Use macOS or Linux with Git, Cargo, a C compiler, curl, tar and Python 3.9 or newer. Run from the repository root with all release tags available. The commands build local copies of the pinned projects without installing them. Each program keeps its original license.

```sh
bench=$(mktemp -d)
mkdir -p "$bench/releases" "$bench/naive-c" "$bench/exploratory"
git tag --list | grep -E '^v[0-9]+[.][0-9]+[.][0-9]+$' | while read -r tag; do
    mkdir "$bench/$tag"
    git archive "$tag" | tar -x -C "$bench/$tag"
    (cd "$bench/$tag" && cargo build --release --locked --bin bfi)
    cp "$bench/$tag/target/release/bfi" "$bench/releases/bfi-${tag#v}"
done
cc -O3 -std=c11 tests/benchmarks/naive.c -o "$bench/naive-c/naive"
cargo build --release --locked
cp target/release/bfi "$bench/candidate"

build_interpreter() (
    set -eu
    mkdir "$bench/$1"
    cd "$bench/$1"
    curl -fsSL "https://codeload.github.com/$2/tar.gz/$3" -o source.tar.gz
    tar -xzf source.tar.gz --strip-components=1
    cargo build --release --locked
)

build_interpreter brust void-hoge/brust c82ecfebcdc8c7015375adc9e06966c405752830
build_interpreter maneren Maneren/brainfuck-rs 64ac87cab79391b1e7298f74a57f2b726d20a535
build_interpreter slerpyyy slerpyyy/rbf d1ef28398e3d5275ef2de0d0bfbf4cd0f3838fcb
build_interpreter exploratory/bfit 64/bfit a953f5999dac3ee173226262c836cecfef81d5db
build_interpreter exploratory/mdl MDLC01/brainfuck-interpreter 3ee2f5f3540362b47db28490bede4940a29f09b9
# bropt also builds a Python extension. On macOS it needs dynamic lookup.
(
    if [ "$(uname -s)" = Darwin ]; then
        export PYO3_PYTHON=/usr/bin/python3
        export RUSTFLAGS="-C link-arg=-undefined -C link-arg=dynamic_lookup"
    fi
    build_interpreter bropt void-hoge/bropt 5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9
)

python3 tests/benchmarks/run.py "$bench" > "$bench/results.csv"
```

To reproduce the original table with the same downloads, point the archived runner at a separate directory. In its CSV, `baseline` means bfi 1.0.1.

```sh
original=$(mktemp -d)
git show 6dd7aa6:tests/benchmarks/run.py > "$original/run.py"
for project in bropt brust maneren slerpyyy; do
    ln -s "$bench/$project" "$original/$project"
done
cp "$bench/releases/bfi-1.0.1" "$original/baseline"
cp "$bench/releases/bfi-1.1.0" "$original/candidate"
python3 "$original/run.py" "$original" > "$original/results.csv"
```

The original runner used Python 3.15.2. The pinned PyO3 dependency of bropt used the system Python 3.9.6. If needed, point `PYO3_PYTHON` at a compatible Python before building bropt. The [raw samples](results.csv) are in nanoseconds. To compare another machine, keep its results separate.
