# Rust Brainfuck interpreter benchmarks

**turbofuck was the fastest of seven Rust interpreters on all 12 programs.** On an Apple M5 Pro, the sum of its median times was **3.41 seconds**. The runner-up, bropt, took **6.12 seconds**. Excluding Counter, turbofuck still led with 3.40 seconds against bropt’s 4.72 seconds.

We tested the interpreter released in [1.2.0](https://github.com/dsretenovic/turbofuck/releases/tag/v1.2.0), when turbofuck was still called `bfi`. All seven interpreters ran without a JIT. We used this suite during development. Different workloads or hardware can change the ranking.

[Raw samples in nanoseconds](results.csv) · [Previous releases and C](#previous-releases-and-c) · [Method](#method) · [Run the benchmarks](#run-the-benchmarks)

## Seven Rust interpreters

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="chart-dark.svg">
  <img alt="Bar chart of the time per benchmark for turbofuck, bropt, brust and bfrs. turbofuck has the shortest bar on all 12 programs." src="chart-light.svg">
</picture>

Each row shows median wall time in milliseconds. **Bold** marks the fastest interpreter. Totals use the unrounded medians. For each program, even turbofuck’s slowest timed run finished ahead of every other interpreter’s fastest completed run.

| Program | turbofuck | bropt | brust | bfrs | rbf | bfit | mdl |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Collatz | **735.72** | 776.77 | 1,391.94 | 1,798.26 | 2,150.24 | 1,869.27 | 2,518.77 |
| Counter | **4.78** | 1,396.54 | 2,064.76 | 2,240.64 | 3,664.53 | 2,098.33 | 4,183.90 |
| EasyOpt | **2.66** | 29.68 | 28.21 | 47.59 | 32.26 | 2,332.04 | 59.21 |
| Factor | **879.95** | 1,030.12 | 1,440.40 | 2,156.19 | 2,200.40 | 3,203.04 | 2,870.15 |
| Hanoi | **5.13** | 10.08 | 83.69 | 156.57 | 81.11 | 3,527.50 | 178.77 |
| Life | **4.65** | 11.01 | 10.15 | 20.51 | 15.30 | 709.96 | 21.50 |
| Long | **20.60** | 31.35 | 441.36 | 735.20 | 555.62 | 3,201.35 | 1,164.58 |
| Mandelbrot | **847.23** | 895.51 | 1,226.27 | 1,675.46 | 1,862.98 | 1,916.50 | 3,274.70 |
| Prime8 | **43.52** | 56.15 | 994.35 | 1,190.97 | 1,031.40 | 2,606.89 | 1,561.74 |
| SelfInt | **469.47** | 1,446.67 | 1,823.88 | 1,646.72 | 2,817.33 | 5,283.29 | 8,794.03 |
| Sudoku | **381.14** | 420.89 | 539.18 | 1,046.09 | 814.64 | 3,209.48 | 1,342.39 |
| awib-0.4 | **12.60** | 16.51 | 17.98 | 21.68 | 19.62 | Crash | Crash |
| Total | **3,407.45** | 6,121.30 | 10,062.17 | 12,735.88 | 15,245.44 | — | — |
| Without Counter | **3,402.68** | 4,724.76 | 7,997.42 | 10,495.24 | 11,580.90 | — | — |

**Two interpreters crashed on awib-0.4.** Both bfit and mdl panicked during warm-up. They have no suite total. On that program turbofuck also beat all four competitors that finished.

**Long is included.** The program prints the cell value 202 once. turbofuck, bfrs, rbf and bfit write the byte `CA`. The other three interpret 202 as the character `Ê` and write UTF-8 bytes `C3 8A`. The [CSV](results.csv) marks those three results as `different` and the comparison accepts both encodings.

## Previous releases and C

1.2.0 matched all three earlier releases and the plain C interpreter byte for byte on every program. It ran faster on each one, cutting the total time by **37.5%** compared with 1.1.0. Times are in milliseconds.

| Program | turbofuck 1.2.0 | 1.1.0 | 1.0.1 | 1.0.0 | Naïve C |
| --- | ---: | ---: | ---: | ---: | ---: |
| Collatz | **735.72** | 1,007.76 | 1,643.89 | 1,644.31 | 3,116.10 |
| Counter | **4.78** | 6.47 | 2,424.12 | 2,416.95 | 3,968.81 |
| EasyOpt | **2.66** | 34.65 | 36.06 | 34.93 | 3,188.10 |
| Factor | **879.95** | 1,727.98 | 2,128.33 | 2,124.79 | 8,827.23 |
| Hanoi | **5.13** | 10.96 | 116.43 | 116.19 | 6,452.18 |
| Life | **4.65** | 10.83 | 21.17 | 21.20 | 1,730.96 |
| Long | **20.60** | 25.02 | 712.29 | 698.91 | 4,862.52 |
| Mandelbrot | **847.23** | 1,309.17 | 2,497.78 | 2,490.01 | 7,456.50 |
| Prime8 | **43.52** | 80.40 | 1,892.54 | 1,893.89 | 4,113.75 |
| SelfInt | **469.47** | 502.95 | 2,055.24 | 2,055.80 | 6,711.30 |
| Sudoku | **381.14** | 717.36 | 1,197.56 | 1,195.82 | 13,922.11 |
| awib-0.4 | **12.60** | 18.04 | 17.82 | 17.89 | 106.32 |
| Total | **3,407.45** | 5,451.59 | 14,743.23 | 14,710.70 | 64,455.89 |

In the earlier [five-interpreter comparison](https://github.com/dsretenovic/turbofuck/blob/6dd7aa6d220774c0c132cc6ffaadfdef9d9a69c5/tests/benchmarks/README.md), 1.1.0 won three programs. We kept those [original samples](results-1.1.0.csv) and timed 1.1.0 again alongside 1.2.0 for the table above.

## How turbofuck speeds up loops

- **Counter** revisits the same cells many times. After 8,192 back jumps, turbofuck can try a loop without input or output on a private copy of 28 cells. It reuses completed iterations only when the loop returns to its starting position and the entire input window matches.
- **SelfInt** scans for zeros. When a program changes the zero it found and scans back with the opposite stride, turbofuck can skip the cells it already knows are nonzero.
- **Short loops** with no input or output can reuse a result when they stay within eight cells, return to their starting cell and all eight initial values match. At a tape edge, turbofuck can fall back to the original instructions to preserve wrapping and error locations.

The [randomized tests](../random_programs.rs) compare the optimized engine with an interpreter that executes individual commands.

## Method

We ran [bropt’s 12 programs and inputs](https://github.com/void-hoge/bropt/tree/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches) on 25 December 2026. The machine had an Apple M5 Pro, 48 GiB of RAM, macOS 27.3.1, Rust 1.100.0 for Arm64 and Python 3.15.2. The build of bropt used the system Python 3.9.6 for PyO3.

| CSV name | Project | Executable |
| --- | --- | --- |
| bropt | [void-hoge/bropt](https://github.com/void-hoge/bropt) | bropt |
| brust | [void-hoge/brust](https://github.com/void-hoge/brust) | brust |
| bfrs | [Maneren/brainfuck-rs](https://github.com/Maneren/brainfuck-rs) | bfrs |
| rbf | [slerpyyy/rbf](https://github.com/slerpyyy/rbf) | rbf |
| bfit | [64/bfit](https://github.com/64/bfit) | bfit |
| mdl | [MDLC01/brainfuck-interpreter](https://github.com/MDLC01/brainfuck-interpreter) | brainfuck-interpreter |

[The runner](run.py) starts a fresh process for one warm-up and each of five measured runs per interpreter and program. It rotates the order on each pass. Timing includes startup, parsing, execution and collecting output through a pipe. Building the executables and checking the bytes happen outside the timer. Each program contributes its median once to the total.

The Rust builds use their release profiles, 8-bit cells and default optimizations. bropt’s optional safety checks are off. bfrs gets 65,536 cells instead of its default 256. The runner removes its mandatory timing line from stdout before comparing bytes. The C baseline precomputes bracket jumps and executes one command at a time. The [included C source](naive.c) adds input checks to the local version used for this run.

The runner checks that output is stable across repetitions. It requires turbofuck and all baselines to match 1.0.1. The only accepted difference is the encoding of Long described above. Any other unexpected output from a competitor excludes that program from the comparison. A crash counts as a win for turbofuck if turbofuck finishes and passes the output checks. A timeout, an ordinary command error or a failure of turbofuck or a baseline stops the run. All 12 programs qualified.

## Run the benchmarks

Run the following from the root of a clone with the release tags available. You need macOS or Linux, Git, Cargo, a C compiler, curl, tar and Python 3.9 or newer. These commands build 1.2.0 and the three earlier releases in a temporary directory. To try your own revision, change `revision`, and from 2.0.0 on also change `bfi` to `turbofuck` in the lines that build it. The runner also picks up any additional `releases/bfi-X.Y.Z` or `releases/turbofuck-X.Y.Z` binaries and checks their versions.

```sh
bench=$(mktemp -d)
mkdir -p "$bench/releases" "$bench/naive-c" "$bench/exploratory"
revision=v1.2.0
for tag in v1.0.0 v1.0.1 v1.1.0; do
    mkdir "$bench/$tag"
    git archive "$tag" | tar -x -C "$bench/$tag"
    (cd "$bench/$tag" && cargo build --release --locked --bin bfi)
    cp "$bench/$tag/target/release/bfi" "$bench/releases/bfi-${tag#v}"
done
mkdir "$bench/source"
git archive "$revision" | tar -x -C "$bench/source"
(cd "$bench/source" && cargo build --release --locked --bin bfi)
cp "$bench/source/target/release/bfi" "$bench/candidate"
cc -O3 -std=c11 "$bench/source/tests/benchmarks/naive.c" -o "$bench/naive-c/naive"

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

python3 "$bench/source/tests/benchmarks/run.py" "$bench" > "$bench/results.csv"
echo "$bench/results.csv"
```

After replacing `results.csv` here, run `python3 tests/benchmarks/chart.py` to redraw the chart.
