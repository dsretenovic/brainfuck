# brainfuck

[![CI](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml/badge.svg)](https://github.com/dsretenovic/brainfuck/actions/workflows/playbook.yml)
[![Latest release](https://img.shields.io/github/v/release/dsretenovic/brainfuck)](https://github.com/dsretenovic/brainfuck/releases/latest)

Brainfuck interpreter written in Rust.

## Install

There's no release yet. Until the first one, install from source with [Rust](https://www.rust-lang.org/tools/install) 1.88 or newer:

```sh
cargo install --locked --git https://github.com/dsretenovic/brainfuck.git
```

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

## Development

```sh
cargo run -- program.bf
cargo test
```

## License

Released under the [MIT License](LICENSE). The programs in [`tests/programs`](tests/programs/README.md) keep their authors' licenses.
