# brainfuck

[![CI](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml/badge.svg)](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml)
[![Latest release](https://img.shields.io/github/v/release/dsretenovic/brainfuck)](https://github.com/dsretenovic/brainfuck/releases/latest)

The fastest of seven Rust Brainfuck interpreters on all 12 benchmarks.
---------------------------------------------------------------------

`bfi` runs Brainfuck on macOS, Linux and Windows without a JIT. On an Apple M5 Pro, it ran Mandelbrot in **847 ms**. Across [all 12 programs](https://github.com/dsretenovic/brainfuck/tree/main/tests/benchmarks), its median times added up to **3.41 seconds**, compared with **6.12 seconds** for the runner-up, `bropt`.

## Install

The 1.1.0 release predates the [optimizations measured here](https://github.com/dsretenovic/brainfuck/pull/22). To run the code on `main`, install from source with Rust 1.88 or newer.

```sh
cargo install --git https://github.com/dsretenovic/brainfuck --locked brainfuck-bfi
```

For the latest published release, use your package manager.

```sh
brew install dsretenovic/tap/brainfuck   # Homebrew, on macOS or Linux
winget install dsretenovic.brainfuck     # Windows
cargo install brainfuck-bfi --locked     # crates.io, with Rust 1.88 or newer
```

Or use the one-line installer, which picks the build for your machine, checks it against the release's `SHA256SUMS` and installs it without `sudo`:

```sh
curl -fsSL https://github.com/dsretenovic/brainfuck/releases/latest/download/brainfuck-installer.sh | sh
```

```powershell
irm https://github.com/dsretenovic/brainfuck/releases/latest/download/brainfuck-installer.ps1 | iex
```

Set `BRAINFUCK_VERSION` to install a specific version, or `BRAINFUCK_INSTALL_DIR` to choose the folder. The [latest release](https://github.com/dsretenovic/brainfuck/releases/latest) also has the binaries themselves, for macOS, Linux and Windows on Arm and Intel/AMD chips.

`bfi update` moves to the latest release the same way bfi was installed. Microsoft reviews every version before it reaches WinGet, which can take days.

## Usage

```sh
bfi program.bf               # run a program
bfi program.bf < input.txt   # give it a file as input
generate | bfi -             # run a program that another command prints
```

The file can have any name. A program reads what you type unless its input comes from a file or a pipe. Ctrl-D ends the input (Ctrl-Z on Windows). PowerShell has no `<`, so use `cmd /c "bfi program.bf < input.txt"` there.

## How programs run

Brainfuck leaves some behavior open. These are bfi's choices and the options that change them:

| | Default | Option |
| --- | --- | --- |
| Cells | 8 bits, and they wrap: 255 + 1 is 0, and 0 - 1 is 255 | `--cell-bits 16` or `--cell-bits 32` |
| Tape | 10,000,000 cells, starting at the first | `--tape <CELLS>`, up to 1,000,000,000 |
| Moving off the tape | Stops the program with an error | `--wrap` joins the two ends |
| `,` at the end of input | Stores 0 | `--eof -1` stores -1, `--eof unchanged` keeps the cell |

- **Cells:** most programs expect 8 bits, and some never finish with more. Larger cells are for the few that count past 255 in one cell. `.` prints a cell's lowest 8 bits.
- **Tape:** 30,000 cells is the tradition, but some programs need more. Memory is used only as far as a program goes.
- **Wrapping:** programs that use cells to the left of the start need `--wrap`, which puts those at the end of the tape.
- **End of input:** 0 suits most programs, such as `,[.,]`, which copies its input. Those written for -1, such as `,+[-.,+]`, don't stop without `--eof -1`.

Input and output are plain bytes. Everything except the eight commands is a comment.

Unmatched brackets are reported before anything runs, and errors say where they are:

```text
bfi: program.bf:3:14: unmatched ]
```

The exit status is 0 when the program reaches its end, 1 when it can't be read or something stops it, and 2 for a mistake in the command.

## Performance

**12 programs, 12 wins.** We compared [`bfi` at `060f7c9`](https://github.com/dsretenovic/brainfuck/commit/060f7c9cb5b5b34c55b58f405022b3ca3e93eba9) with six other Rust interpreters running without a JIT. Each time below is the median of five runs after one warm-up, including startup, parsing and output.

| Program | bfi | Next fastest | bfi 1.1.0 |
| --- | ---: | ---: | ---: |
| Mandelbrot | **847.23 ms** | 895.51 ms (bropt) | 1,309.17 ms |
| Sudoku | **381.14 ms** | 420.89 ms (bropt) | 717.36 ms |
| Factor | **879.95 ms** | 1,030.12 ms (bropt) | 1,727.98 ms |
| EasyOpt | **2.66 ms** | 28.21 ms (brust) | 34.65 ms |

On the Apple M5 Pro, this build took **37.5% less time** than the published 1.1.0 release across the suite and produced identical output on every program. Other programs and processors can give different rankings.

[All timings and reproduction steps](https://github.com/dsretenovic/brainfuck/tree/main/tests/benchmarks) · [Raw samples](https://github.com/dsretenovic/brainfuck/blob/main/tests/benchmarks/results.csv)

## Development

```sh
cargo run --release --locked -- program.bf
cargo test
```

## License

Released under the [MIT License](LICENSE). The programs in [`tests/programs`](tests/programs/README.md) keep their authors' licenses.
