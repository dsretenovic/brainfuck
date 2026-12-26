# Brainfuck benchmarks

Our goal is to run each program faster than every other correct interpreter in the same mode, whatever language it uses. A fast total can hide a loss on an individual program.

[Goals](#goals) · [Program catalog](PROGRAMS.md) · [Results](#standard-results) · [Method](#method) · [Reproduce](#run-the-benchmarks) · [History](#history)

## Goals

| Goal | Latest evidence |
| --- | --- |
| Lead on every [standard program](PROGRAMS.md#standard) without a JIT | <!-- score:begin -->**15/15** at [`ea5a853`](https://github.com/dsretenovic/turbofuck/commit/ea5a8533dca0a02129aea20b63417ac0fd7a4b64) on Apple M5 Pro · macOS 27.3.1 · arm64<!-- score:end --> |
| Lead on every additional [heavy program](PROGRAMS.md#heavy) without a JIT | [PR #50](https://github.com/dsretenovic/turbofuck/pull/50) reported 36/36 alongside the original 12, measured at [`956c88a`](https://github.com/dsretenovic/turbofuck/commit/956c88ab5d8bffda05ede7f8b6ba7d5976b6c456). A full run under the current method is pending. |
| Lead on every [short program](PROGRAMS.md#short) without a JIT | [PR #50](https://github.com/dsretenovic/turbofuck/pull/50) reported 87 ahead, 45 within 2% and none further behind, measured at [`956c88a`](https://github.com/dsretenovic/turbofuck/commit/956c88ab5d8bffda05ede7f8b6ba7d5976b6c456). The 45 are too close to count as leads. |
| Offer a JIT mode alongside the interpreter | Only the interpreter is available. It selects precompiled routines for common loops. |
| Lead on the same programs with JIT enabled | Pending a JIT. Use the same inputs and output checks, and rank only JIT runs. |
| Verify the results across architectures | Measured on Apple silicon. Linux x86-64 and the other supported targets still need independent runs. |

The standard score comes from the [raw samples](results.csv). The two wider surveys were development checks with a narrower selection of rivals and different timing rules. The PRs report counts without a full matrix of timings. A lead here applies to the measured builds, programs and machine.

## Standard results

<!-- benchmark:begin -->

Among 13 non-JIT interpreters, turbofuck [`ea5a853`](https://github.com/dsretenovic/turbofuck/commit/ea5a8533dca0a02129aea20b63417ac0fd7a4b64) was fastest on **15 of 15 standard programs**. The medians add up to **4.99 seconds**.

Apple M5 Pro · macOS 27.3.1 · arm64 · 2026-12-25 · 3 timed runs per program after one warm-up

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="chart-dark.svg">
  <img alt="Non-JIT median times for turbofuck ea5a853 and the fastest rival on each program. turbofuck led on 15 of 15." src="chart-light.svg">
</picture>

<!-- benchmark:end -->

Each pair compares turbofuck with the fastest rival that produced the expected bytes. The tables split the roster for readability and repeat turbofuck. **Bold** marks the lowest median across both tables. All times are milliseconds.

<!-- tables:begin -->

Rivals produced valid timings in **163 of 180** attempts. On **15 of 15 programs**, turbofuck’s slowest timed run beat every valid rival’s fastest timed run.

| Program | turbofuck | bffsree | bf-cpp | bf2run | bfi | brainforked | tritium |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Collatz | **418.26** | 859.73 | 716.91 | 820.79 | 1,239.60 | 1,048.11 | 830.38 |
| Counter | **3.60** | 1,689.15 | 1,097.17 | 915.60 | 1,394.31 | 1,994.87 | 1,232.84 |
| EasyOpt | **2.62** | 22.01 | 30.23 | 21.71 | 25.44 | 588.25 | 11.25 |
| Factor | **412.95** | 922.48 | 878.96 | 1,402.79 | 1,370.60 | 1,416.59 | 1,264.55 |
| Hanoi | **5.86** | 8.13 | 48.31 | 9.24 | 51.94 | 8.16 | 13.52 |
| Life | **4.03** | 10.09 | 10.66 | 9.93 | 10.63 | 12.22 | 9.77 |
| Long | **10.87** | 28.93 | 249.39 | 406.13 | 375.34 | 532.03 | 25.96 |
| Mandelbrot | **241.82** | 299.74 | 712.56 | 1,161.30 | 1,364.02 | 691.13 | 1,015.84 |
| Prime8 | **14.60** | 50.53 | 583.95 | 48.83 | 683.84 | 1,562.00 | 48.14 |
| SelfInt | **308.25** | 1,278.06 | 2,156.44 | 2,203.24 | 2,636.53 | 2,523.11 | 1,521.49 |
| Sudoku | **247.82** | 452.02 | 364.23 | 535.14 | different | crash | 399.47 |
| awib-0.4 | **10.19** | crash | crash | 11.53 | 11.87 | crash | 14.74 |
| go2bf binary tree | **466.86** | 968.71 | 2,124.33 | 2,285.40 | 2,190.71 | 2,396.89 | 2,166.87 |
| go2bf Fibonacci | **734.52** | 1,798.40 | 3,653.84 | 3,992.76 | 4,086.57 | 3,922.06 | 3,768.94 |
| go2bf Mandelbrot | **2,107.27** | 3,230.11 | 3,646.50 | 3,759.02 | 4,067.03 | 4,160.17 | 3,592.48 |
| Total | 4,989.53 | — | — | 17,583.40 | — | — | 15,916.25 |

| Program | turbofuck | bropt | brust | bfrs | rbf | bfit | mdl |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Collatz | **418.26** | 808.85 | 1,451.26 | 1,862.60 | 2,123.27 | 1,947.23 | 2,637.53 |
| Counter | **3.60** | 1,457.68 | 2,153.74 | 2,344.37 | 3,789.70 | 2,198.60 | 4,319.97 |
| EasyOpt | **2.62** | 30.61 | 30.23 | 47.58 | 32.90 | 2,419.50 | 56.49 |
| Factor | **412.95** | 1,068.07 | 1,576.70 | 2,215.75 | 2,281.38 | 3,364.74 | 2,927.33 |
| Hanoi | **5.86** | 9.98 | 89.38 | 158.72 | 83.11 | 3,742.55 | 180.55 |
| Life | **4.03** | 10.55 | 10.68 | 20.59 | 15.56 | 733.37 | 19.86 |
| Long | **10.87** | different | different | 751.15 | 569.20 | 3,340.26 | different |
| Mandelbrot | **241.82** | 946.75 | 1,301.34 | 1,769.87 | 1,896.62 | 2,033.86 | 3,313.76 |
| Prime8 | **14.60** | 57.94 | 1,059.16 | 1,241.41 | 1,082.99 | 2,723.93 | 1,643.04 |
| SelfInt | **308.25** | 1,664.84 | 2,060.29 | 1,801.86 | 3,069.22 | 5,705.59 | timeout |
| Sudoku | **247.82** | 445.89 | 580.75 | 1,113.43 | 837.48 | 3,446.20 | 1,432.94 |
| awib-0.4 | **10.19** | 18.22 | 19.87 | 23.79 | 21.24 | crash | crash |
| go2bf binary tree | **466.86** | 2,238.86 | 2,341.81 | 2,456.70 | 3,132.45 | timeout | timeout |
| go2bf Fibonacci | **734.52** | 3,972.92 | 3,918.66 | 4,170.14 | 5,155.80 | timeout | timeout |
| go2bf Mandelbrot | **2,107.27** | 4,127.47 | 4,416.39 | 5,193.31 | 5,945.15 | timeout | timeout |
| Total | 4,989.53 | — | — | 25,171.28 | 30,036.07 | — | — |

<!-- tables:end -->

A dash means the interpreter has no complete suite total. `different` means the output bytes differed, `crash` a signal or panic, `error` another nonzero exit, `stderr` an unexpected diagnostic and `timeout` a run over the time limit. For example, Long writes the single byte `CA`. Some interpreters encode it as UTF-8 `C3 8A`. This comparison requires the exact byte.

## Programs and inputs

[PROGRAMS.md](PROGRAMS.md) links every upstream program and input. The runner reads these two manifests directly.

- [standard.csv](standard.csv) has the 12 [bropt programs](https://github.com/void-hoge/bropt/tree/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches) and three [go2bf programs from bffsree](https://github.com/sreekotay/bffsree/tree/38f0eef78978193da9fa985965379e8dbf4a2d9b/comparison). The additions run recursive Fibonacci at 26, traverse a depth-seven binary tree 100 times and draw a 65 × 41 fixed-point Mandelbrot image. The last is distinct from the original Mandelbrot.
- [extended.csv](extended.csv) lists 36 additional heavy and 132 short programs. These are fixed groups from the development surveys. Their names describe the original workloads, so a speedup never moves a program between groups. Both Impeccable variants are excluded because their 17-byte cutoff mainly measures output buffering. For endless programs, `cap` sets the number of bytes to read before stopping the process. Buffering can dominate those times.

[prepare.py](prepare.py) downloads the files into your benchmark directory. [sources.csv](sources.csv) pins Git revisions and records the two web archives. The manifests pin SHA-256 hashes of the source, input and expected output, including files on sites without versioned URLs. Blank stdin means EOF. `generated:` identifies deterministic input recipes in the script. `code:` keeps only the eight Brainfuck commands from the named source and appends `!`.

The programs keep their upstream licenses. The manifests and download instructions let you run the benchmarks without bundling third-party code in this repository or crate. Check the original files and terms before redistributing them. For example, [Factor](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Factor.b) carries Brian Raiter's GPL notice.

## Method

**Non-JIT.** Every entry interprets the program. Tritium is built with its JIT backends disabled and forced into interpreter mode with `-r`. Its `-b -z` select byte cells and zero at EOF. `bf2run` is a separate interpreter from the same project. The Rust `rbf` below is slerpyyy's interpreter. The lukad project only supplies programs in the extended set.

**JIT.** There is no JIT leaderboard yet. Once turbofuck has that mode, run it and every eligible rival with JIT enabled on the same manifests. Include compilation in process time, record each backend and its flags, and publish separate samples, tables and charts. Never pool the two modes or count ahead-of-time compilation as a JIT.

<!-- roster:begin -->

| Interpreter | Source | Arguments before the file |
| --- | --- | --- |
| bffsree | [sreekotay/bffsree](https://github.com/sreekotay/bffsree/tree/38f0eef78978193da9fa985965379e8dbf4a2d9b) | None |
| bf-cpp | [Jumbub/bf-cpp](https://github.com/Jumbub/bf-cpp/tree/a7c99b1c98d56534c77edb7c1fe47aae9975d00e) | None |
| bf2run | [rdebath/Brainfuck](https://github.com/rdebath/Brainfuck/tree/525d346c006ea30dfc847ae3b32ed44d44fa9925) | `-b` |
| bfi | [thehxdev/bfi](https://github.com/thehxdev/bfi/tree/3be6fc5243b963424b0cf908ed433de950163817) | None |
| brainforked | [JohnCGriffin/BrainForked](https://github.com/JohnCGriffin/BrainForked/tree/ab96b84a7c3371b6b168dcaac79166488f3712ae) | None |
| tritium | [rdebath/Brainfuck](https://github.com/rdebath/Brainfuck/tree/525d346c006ea30dfc847ae3b32ed44d44fa9925) | `-r -b -z` |
| bropt | [void-hoge/bropt](https://github.com/void-hoge/bropt/tree/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9) | None |
| brust | [void-hoge/brust](https://github.com/void-hoge/brust/tree/c82ecfebcdc8c7015375adc9e06966c405752830) | None |
| bfrs | [Maneren/brainfuck-rs](https://github.com/Maneren/brainfuck-rs/tree/64ac87cab79391b1e7298f74a57f2b726d20a535) | `-m 65536` |
| rbf | [slerpyyy/rbf](https://github.com/slerpyyy/rbf/tree/d1ef28398e3d5275ef2de0d0bfbf4cd0f3838fcb) | None |
| bfit | [64/bfit](https://github.com/64/bfit/tree/a953f5999dac3ee173226262c836cecfef81d5db) | None |
| mdl | [MDLC01/brainfuck-interpreter](https://github.com/MDLC01/brainfuck-interpreter/tree/3ee2f5f3540362b47db28490bede4940a29f09b9) | None |

<!-- roster:end -->

[build.sh](build.sh) records the exact build commands. Rust uses locked release profiles. The C and C++ builds use `-O3`. bffsree uses its fast configuration, bf-cpp and bfi use native CPU settings, and bropt's optional safety checks are off. Tape sizes and bounds checks differ between implementations. bfrs gets 65,536 cells. turbofuck uses its defaults. The recorded standard run used Rust 1.100.0, Apple Clang 21.0.0 and Python 3.15.2.

[run.py](run.py) starts one fresh process at a time and rotates the order by one interpreter after each pass. Wall time includes startup, parsing, optimization, execution and collecting output through pipes. Building, downloading and checking the output are outside the timer. Each total sums unrounded program medians. Rank by the lowest unrounded median on each program, with no win for a tie. Small differences can be noise.

For the 25 December run, a clean rebuild revealed that the cached Tritium binary still offered an optional C compiler backend. Both builds used `-r`. We repeated all 15 programs with the compiler backend removed, alternating that build with turbofuck. The table uses all three new Tritium samples per program and keeps the original turbofuck samples from the full roster. The extra turbofuck checks do not enter its score.

Every warm-up and timed run must succeed within 10 seconds and match the output hash. The runner strips only bfrs's mandatory timing line. A failed rival gets a status and no time for that program. Only successful timings compete for first place. A turbofuck failure stops the run. Publishing requires a valid rival for every program.

The original 12 expected outputs came from version 1.0.1. The go2bf checks use `121393` and `3264000` followed by a newline and an independently calculated image from the [fixed-point algorithm](https://github.com/sreekotay/bffsree/blob/38f0eef78978193da9fa985965379e8dbf4a2d9b/comparison/programs/mandelbrot.go). Extended hashes record the output of `ea5a853` as regression checks. Matching one input alone cannot establish general correctness.

### What the interpreter optimizes

[The parser](../../src/program.rs) starts with simple steps and waits until a loop has run often enough to justify more analysis. [Loop routines](../../src/machine/nest.rs) can then handle a whole nest of loops at once. These routines are part of the executable. The interpreter selects one based on the loops it sees at runtime.

Counter benefits from [reusing loop results](../../src/machine.rs) when the starting cells match. SelfInt repeatedly searches for zero, so it can skip cells already known to be nonzero. Near a tape edge, the original steps preserve wrapping and the exact error location. [Randomized tests](../random_programs.rs) compare the shortcuts with single-command execution.

## Run the benchmarks

From the repository root on macOS or Linux, use Python 3.9+, Git, curl, tar, a C compiler, a C++23 compiler, Cargo and the Python development files for bropt. Start with an empty directory. To fetch just the programs, run the first block. Omit `--extended` for just the standard set.

```sh
bench=$(mktemp -d)
python3 -B tests/benchmarks/prepare.py "$bench" --extended
```

You can check your own build against all expected outputs without building any rivals.

```sh
cargo build --release --locked
for suite in standard heavy short; do
    python3 -B tests/benchmarks/run.py "$bench" --suite "$suite" --verify target/release/turbofuck
done
```

### Compare all interpreters

Use this commit to reproduce the chart, or set `revision=HEAD` to test a newer commit.

<!-- revision:begin -->

```sh
revision=ea5a8533dca0a02129aea20b63417ac0fd7a4b64
```

<!-- revision:end -->

```sh
sh tests/benchmarks/build.sh "$bench" "$revision"
host="$(uname -srm)"
python3 -B tests/benchmarks/run.py "$bench" --host "$host" > "$bench/results.csv"
```

Include the CPU model in `host` when publishing. The build script fetches the standard programs and all competitors automatically. To check outputs quickly or run either extended suite after fetching it, use these commands.

```sh
python3 -B tests/benchmarks/run.py "$bench" --verify
python3 -B tests/benchmarks/run.py "$bench" --suite heavy --host "$host" > "$bench/heavy.csv"
python3 -B tests/benchmarks/run.py "$bench" --suite short --host "$host" > "$bench/short.csv"
```

`--rounds N` changes the number of measured runs. For a separate historical comparison, `--baselines` adds [naive C](naive.c) and any executables named `releases/turbofuck-X.Y.Z` under the benchmark directory. These get a 120-second limit and stay outside the leaderboard.

### Update the published results

Archive the old samples with a distinct name and link them in [History](#history). Replace `tests/benchmarks/results.csv` with one complete standard run. Update the toolchain details above and the affected goals with evidence. Run these checks from the repository root.

```sh
python3 -B tests/benchmarks/report.py
python3 -B tests/benchmarks/report.py --check
python3 -B tests/benchmarks/test_run.py
```

The report regenerates both README summaries, the standard score, tables, light and dark charts and program catalog. The check rejects stale outputs, mixed revisions, incomplete rosters and other modes. The `suite_sha256` column ties the samples to the manifest, interpreter revisions, arguments and time limit. Keep each machine's measurements separate.

## History

The non-JIT engine learned to run whole nests of loops in [PR #42](https://github.com/dsretenovic/turbofuck/pull/42). The original 12 and the additional 36 then led in the development survey. The short-program survey tracked startup work separately. It compared turbofuck with bffsree, bf-cpp, bf2run and bfi using a 2% band for close results.

| Short-program survey | Ahead | Within 2% | Behind |
| --- | ---: | ---: | ---: |
| Before [startup and loading changes](https://github.com/dsretenovic/turbofuck/pull/44) | 19 | 2 | 111 |
| After those changes | 46 | 19 | 67 |
| After [faster file arguments](https://github.com/dsretenovic/turbofuck/pull/46) | 50 | 33 | 49 |
| After [closing the largest gaps](https://github.com/dsretenovic/turbofuck/pull/50) | 87 | 45 | 0 |

### Release comparisons

- [2.0.0 samples](results-2.0.0.csv) · [original method and tables](https://github.com/dsretenovic/turbofuck/tree/ea5a8533dca0a02129aea20b63417ac0fd7a4b64/tests/benchmarks). On the original 12 programs, turbofuck led on 10. Tritium **without a JIT** led on Prime8 and Sudoku. That run allowed two encodings of Long and used five measured runs. The suite, roster and output rule have since changed.
- [1.1.0 samples](results-1.1.0.csv) · [original comparison](https://github.com/dsretenovic/turbofuck/tree/6dd7aa6d220774c0c132cc6ffaadfdef9d9a69c5/tests/benchmarks).
