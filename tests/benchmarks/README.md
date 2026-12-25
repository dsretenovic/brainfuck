# Brainfuck interpreter benchmarks

**turbofuck was the fastest of eight interpreters on 10 of 12 programs.** The C interpreter Tritium was faster on the other two:

- **Prime8:** Tritium took 39.16 ms and turbofuck 43.72 ms.
- **Sudoku:** Tritium took 384.20 ms and turbofuck 393.91 ms. Their runs overlapped, so this one is close to a tie.

We tested the interpreter released in [2.0.0](https://github.com/dsretenovic/turbofuck/releases/tag/v2.0.0), which is the same as in 1.2.0, on an Apple M5 Pro. All eight interpreters ran without a JIT. We used this suite during development. Different workloads or hardware can change the ranking.

[Raw samples in nanoseconds](results.csv) · [Previous releases and C](#previous-releases-and-c) · [Method](#method) · [Run the benchmarks](#run-the-benchmarks)

## Eight interpreters

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="chart-dark.svg">
  <img alt="Bar chart of the time per benchmark for turbofuck, tritium, bropt and brust. turbofuck has the shortest bar on every program except Prime8 and Sudoku, where tritium does." src="chart-light.svg">
</picture>

Each row shows median wall time in milliseconds. **Bold** marks the fastest interpreter. Totals use the unrounded medians. On the 10 programs turbofuck won, even its slowest timed run finished ahead of every other interpreter’s fastest completed run.

| Program | turbofuck | tritium | bropt | brust | bfrs | rbf | bfit | mdl |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Collatz | **755.73** | 796.42 | 774.05 | 1,366.14 | 1,793.88 | 2,127.33 | 1,813.74 | 2,497.39 |
| Counter | **4.26** | 1,127.65 | 1,445.30 | 2,046.95 | 2,255.63 | 3,632.44 | 2,097.29 | 4,120.50 |
| EasyOpt | **2.66** | 12.12 | 27.86 | 28.01 | 46.36 | 32.08 | 2,294.12 | 58.03 |
| Factor | **868.03** | 1,209.24 | 1,019.49 | 1,434.80 | 2,118.62 | 2,221.10 | 3,187.34 | 2,851.00 |
| Hanoi | **5.21** | 14.01 | 9.77 | 82.98 | 152.59 | 82.49 | 3,528.08 | 177.81 |
| Life | **4.36** | 10.07 | 10.26 | 10.00 | 20.32 | 15.26 | 716.96 | 21.33 |
| Long | **20.30** | 23.49 | 29.15 | 440.58 | 732.11 | 552.69 | 3,136.48 | 1,135.63 |
| Mandelbrot | **839.66** | 946.80 | 893.61 | 1,233.75 | 1,684.28 | 1,850.72 | 1,914.51 | 3,275.91 |
| Prime8 | 43.72 | **39.16** | 56.07 | 994.09 | 1,198.18 | 1,038.78 | 2,597.59 | 1,589.30 |
| SelfInt | **468.96** | 1,455.81 | 1,454.45 | 1,826.97 | 1,641.93 | 2,816.55 | 5,376.71 | 8,835.63 |
| Sudoku | 393.91 | **384.20** | 429.27 | 550.88 | 1,066.35 | 812.89 | 3,249.76 | 1,328.38 |
| awib-0.4 | **12.70** | 13.94 | 16.67 | 18.49 | 21.86 | 19.87 | Crash | Crash |
| Total | **3,419.52** | 6,032.91 | 6,165.95 | 10,033.64 | 12,732.12 | 15,202.19 | — | — |
| Without Counter | **3,415.25** | 4,905.26 | 4,720.65 | 7,986.69 | 10,476.49 | 11,569.76 | — | — |

**Two interpreters crashed on awib-0.4.** Both bfit and mdl panicked during warm-up. They have no suite total. On that program turbofuck also beat all five competitors that finished.

**Long is included.** The program prints the cell value 202 once. turbofuck, tritium, bfrs, rbf and bfit write the byte `CA`. The other three interpret 202 as the character `Ê` and write UTF-8 bytes `C3 8A`. The [CSV](results.csv) marks those three results as `different` and the comparison accepts both encodings.

## Previous releases and C

2.0.0 matched 1.1.0, 1.0.1, 1.0.0 and the plain C interpreter byte for byte on every program. It ran faster on each one, cutting the total time by **37.1%** compared with 1.1.0. Times are in milliseconds.

| Program | turbofuck 2.0.0 | 1.1.0 | 1.0.1 | 1.0.0 | Naïve C |
| --- | ---: | ---: | ---: | ---: | ---: |
| Collatz | **755.73** | 1,000.60 | 1,643.33 | 1,629.96 | 3,042.52 |
| Counter | **4.26** | 6.34 | 2,418.88 | 2,427.12 | 4,058.02 |
| EasyOpt | **2.66** | 34.44 | 36.40 | 35.38 | 3,211.08 |
| Factor | **868.03** | 1,709.81 | 2,143.52 | 2,135.93 | 9,479.35 |
| Hanoi | **5.21** | 11.04 | 116.91 | 115.61 | 6,513.91 |
| Life | **4.36** | 11.02 | 21.18 | 21.16 | 1,684.34 |
| Long | **20.30** | 24.44 | 688.92 | 684.92 | 4,786.05 |
| Mandelbrot | **839.66** | 1,309.70 | 2,491.40 | 2,493.75 | 6,777.32 |
| Prime8 | **43.72** | 80.90 | 1,896.91 | 1,897.09 | 4,104.90 |
| SelfInt | **468.96** | 500.94 | 2,095.12 | 2,060.59 | 6,696.09 |
| Sudoku | **393.91** | 727.85 | 1,207.02 | 1,207.97 | 15,026.21 |
| awib-0.4 | **12.70** | 17.90 | 18.17 | 18.22 | 108.32 |
| Total | **3,419.52** | 5,434.97 | 14,777.76 | 14,727.71 | 65,488.11 |

In the earlier [five-interpreter comparison](https://github.com/dsretenovic/turbofuck/blob/6dd7aa6d220774c0c132cc6ffaadfdef9d9a69c5/tests/benchmarks/README.md), 1.1.0 won three programs. We kept those [original samples](results-1.1.0.csv) and timed 1.1.0 again alongside 2.0.0 for the table above.

## How turbofuck speeds up loops

- **Counter** revisits the same cells many times. After 8,192 back jumps, turbofuck can try a loop without input or output on a private copy of 28 cells. It reuses completed iterations only when the loop returns to its starting position and the entire input window matches.
- **SelfInt** scans for zeros. When a program changes the zero it found and scans back with the opposite stride, turbofuck can skip the cells it already knows are nonzero.
- **Short loops** with no input or output can reuse a result when they stay within eight cells, return to their starting cell and all eight initial values match. At a tape edge, turbofuck can fall back to the original instructions to preserve wrapping and error locations.

The [randomized tests](../random_programs.rs) compare the optimized engine with an interpreter that executes individual commands.

## Method

We ran [bropt’s 12 programs and inputs](https://github.com/void-hoge/bropt/tree/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches) on 25 December 2026. The machine had an Apple M5 Pro, 48 GiB of RAM, macOS 27.3.1, Rust 1.100.0 for Arm64, Apple Clang 21.0.0 and Python 3.15.2. The build of bropt used the system Python 3.9.6 for PyO3.

| CSV name | Project | Executable |
| --- | --- | --- |
| tritium | [rdebath/Brainfuck](https://github.com/rdebath/Brainfuck) | bfi, in `tritium` |
| bropt | [void-hoge/bropt](https://github.com/void-hoge/bropt) | bropt |
| brust | [void-hoge/brust](https://github.com/void-hoge/brust) | brust |
| bfrs | [Maneren/brainfuck-rs](https://github.com/Maneren/brainfuck-rs) | bfrs |
| rbf | [slerpyyy/rbf](https://github.com/slerpyyy/rbf) | rbf |
| bfit | [64/bfit](https://github.com/64/bfit) | bfit |
| mdl | [MDLC01/brainfuck-interpreter](https://github.com/MDLC01/brainfuck-interpreter) | brainfuck-interpreter |

[The runner](run.py) starts a fresh process for one warm-up and each of five measured runs per interpreter and program. It rotates the order on each pass. Timing includes startup, parsing, execution and collecting output through a pipe. Building the executables and checking the bytes happen outside the timer. Each program contributes its median once to the total.

The Rust builds use their release profiles, 8-bit cells and default optimizations. Tritium is written in C and built without its JITs. It runs with `-r -b -z`, which select its interpreter, 8-bit cells and 0 at the end of input. bropt’s optional safety checks are off. bfrs gets 65,536 cells instead of its default 256. The runner removes its mandatory timing line from stdout before comparing bytes. The C baseline precomputes bracket jumps and executes one command at a time. The [included C source](naive.c) adds input checks to the local version used for this run.

The runner checks that output is stable across repetitions. It requires turbofuck and all baselines to match 1.0.1. The only accepted difference is the encoding of Long described above. Any other unexpected output from a competitor excludes that program from the comparison. A crash counts as a win for turbofuck if turbofuck finishes and passes the output checks. A timeout, an ordinary command error or a failure of turbofuck or a baseline stops the run. All 12 programs qualified.

## Run the benchmarks

Run the following from the root of a clone with the release tags available. You need macOS or Linux, Git, Cargo, a C compiler, curl, tar and Python 3.9 or newer. These commands build 2.0.0 and the three releases it's compared with in a temporary directory. To try your own revision, change `revision`. The runner also picks up any additional `releases/turbofuck-X.Y.Z` binaries and checks their versions.

```sh
bench=$(mktemp -d)
mkdir -p "$bench/releases" "$bench/naive-c" "$bench/exploratory"
revision=v2.0.0

# Builds a revision and copies its program, whatever its file is called.
build_revision() (
    set -eu
    mkdir "$bench/$2"
    git archive "$1" | tar -x -C "$bench/$2"
    cd "$bench/$2"
    cargo build --release --locked
    find target/release -maxdepth 1 -type f -perm -u+x -exec cp {} "$bench/$3" \;
)

for version in 1.0.0 1.0.1 1.1.0; do
    build_revision "v$version" "v$version" "releases/turbofuck-$version"
done
build_revision "$revision" source candidate
cc -O3 -std=c11 "$bench/source/tests/benchmarks/naive.c" -o "$bench/naive-c/naive"

build_interpreter() (
    set -eu
    mkdir "$bench/$1"
    cd "$bench/$1"
    curl -fsSL "https://codeload.github.com/$2/tar.gz/$3" -o source.tar.gz
    tar -xzf source.tar.gz --strip-components=1
    cargo build --release --locked
)

# Tritium is C, and its JITs are left out.
(
    set -eu
    mkdir "$bench/tritium"
    cd "$bench/tritium"
    curl -fsSL https://codeload.github.com/rdebath/Brainfuck/tar.gz/525d346c006ea30dfc847ae3b32ed44d44fa9925 -o source.tar.gz
    tar -xzf source.tar.gz --strip-components=1
    cd tritium
    cc -O3 -fwrapv -w -DCNF -DPD_GMP -DDISABLE_DYNASM -DDISABLE_TCCLIB -DDISABLE_GNULIGHTNING \
        -DDISABLE_DLOPEN '-DVERSION="525d346"' ./*.c -o bfi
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
