# turbofuck

[![CI](https://github.com/dsretenovic/turbofuck/actions/workflows/playbook.yml/badge.svg)](https://github.com/dsretenovic/turbofuck/actions/workflows/playbook.yml)
[![Latest release](https://img.shields.io/github/v/release/dsretenovic/turbofuck)](https://github.com/dsretenovic/turbofuck/releases/latest)

The fastest Brainfuck interpreter, written in Rust.
---------------------------------------------------

`turbofuck` runs Brainfuck programs in your terminal, on macOS, Linux and Windows. See [how it compares](#performance) with other interpreters.

## Install

```sh
brew install dsretenovic/tap/turbofuck   # Homebrew, on macOS or Linux
winget install dsretenovic.turbofuck     # Windows
cargo install turbofuck --locked         # crates.io, with Rust 1.88 or newer
```

Or use the one-line installer, which picks the build for your machine, checks it against the release's `SHA256SUMS` and installs it without `sudo`:

```sh
curl -fsSL https://github.com/dsretenovic/turbofuck/releases/latest/download/turbofuck-installer.sh | sh
```

```powershell
irm https://github.com/dsretenovic/turbofuck/releases/latest/download/turbofuck-installer.ps1 | iex
```

Set `TURBOFUCK_VERSION` to install a specific version, or `TURBOFUCK_INSTALL_DIR` to choose the folder. The [latest release](https://github.com/dsretenovic/turbofuck/releases/latest) also has the binaries themselves, for macOS, Linux and Windows on Arm and Intel/AMD chips.

`turbofuck update` moves to the latest release the same way turbofuck was installed. Microsoft reviews every version before it reaches WinGet, which can take days.

## Usage

```sh
turbofuck program.bf               # run a program
turbofuck program.bf < input.txt   # give it a file as input
generate | turbofuck -             # run a program that another command prints
```

The file can have any name. A program reads what you type unless its input comes from a file or a pipe. Ctrl-D ends the input (Ctrl-Z on Windows). PowerShell has no `<`, so use `cmd /c "turbofuck program.bf < input.txt"` there.

## How programs run

Brainfuck leaves some behavior open. These are turbofuck's choices and the options that change them:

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
turbofuck: program.bf:3:14: unmatched ]
```

The exit status is 0 when the program reaches its end, 1 when it can't be read or something stops it, and 2 for a mistake in the command.

## Performance

`turbofuck` gets through all the common Brainfuck benchmarks, like Mandelbrot, Collatz, Counter, Factor and Sudoku, in **3.4 seconds** total. The next fastest interpreter takes 6.1 seconds, and a naive one written in C takes 64.5.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/dsretenovic/turbofuck/main/tests/benchmarks/chart-dark.svg">
  <img alt="Bar chart of the time per benchmark for turbofuck, bropt, brust and bfrs. turbofuck has the shortest bar on all 12 programs." src="https://raw.githubusercontent.com/dsretenovic/turbofuck/main/tests/benchmarks/chart-light.svg">
</picture>

These times are from an Apple M5 Pro. The [full benchmarks](https://github.com/dsretenovic/turbofuck/tree/main/tests/benchmarks) have every program, every interpreter and the steps to run them yourself.

## Development

```sh
cargo run --release --locked -- program.bf
cargo test
```

## License

Released under the [MIT License](LICENSE). The programs in [`tests/programs`](tests/programs/README.md) keep their authors' licenses.
