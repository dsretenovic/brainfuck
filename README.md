# brainfuck

[![CI](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml/badge.svg)](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml)
[![Latest release](https://img.shields.io/github/v/release/dsretenovic/brainfuck)](https://github.com/dsretenovic/brainfuck/releases/latest)

Brainfuck interpreter written in Rust.

## Install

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

The file can have any name. A program reads what you type unless its input comes from a file or a pipe; Ctrl-D ends the input (Ctrl-Z on Windows). PowerShell has no `<`, so use `cmd /c "bfi program.bf < input.txt"` there.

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

On an Apple M5 Pro, bfi 1.1.0 had the **lowest total time among five Rust interpreters** running without a JIT. Across all 12 programs, the medians added up to 5.54 seconds for bfi and 6.20 for bropt. bfi won Counter, Long and SelfInt, and bropt won the other nine. The comparison includes Long, where bfi writes one raw byte and bropt and brust encode the same value as UTF-8.

[See the timings, how the ranking changes without Counter, and how to reproduce the comparison](https://github.com/dsretenovic/brainfuck/tree/main/tests/benchmarks).

## Development

```sh
cargo run -- program.bf
cargo test
```

## License

Released under the [MIT License](LICENSE). The programs in [`tests/programs`](tests/programs/README.md) keep their authors' licenses.
