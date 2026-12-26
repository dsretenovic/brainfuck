# turbofuck

A Brainfuck interpreter in Rust. The repo, the crate and the command are all
named `turbofuck`.

## Commands

```sh
cargo run -- program.bf
cargo fmt --all --check && cargo clippy --all-targets --all-features --locked -- -D warnings && cargo test --all-features --locked
```

## Layout

- `src/program.rs` parses and `src/machine.rs` runs. Neither knows about files,
  terminals or options, so the engine is tested on its own.
- A loop and the loops in it run in one go: `src/program/nest.rs` works out what
  a loop does and `src/machine/nest.rs` has a routine for each common shape. Its
  `unsafe` code relies on every stretch of cells being checked before it's
  touched. The original steps stay in place for whatever a routine can't do, and
  near the ends of the tape.
- A program starts with its plain steps. Its loops are only worked out once it has
  spent some time in them, because that takes longer than many programs run.
  `Patience` in `src/program.rs` says when, and the random programs also try it at
  every jump. A loop inside another makes a difference to both, so the last step is
  always to work out everything together.
- `src/cli.rs` reads the options and draws the help, `src/console.rs` is the
  program's input and output, and `src/update.rs` is `turbofuck update`.
- What a program prints goes out in blocks, and `src/console/` sees to blocks that
  don't fill up: with a timer on Linux and macOS, because starting a thread takes
  longer than many programs run, and with a thread elsewhere.
- A file name on its own skips clap, to start faster. That's a single exception:
  don't extend it, and don't take it as a precedent. clap parses everything else.
- `src/start.rs` replaces Rust's own start-up on Macs with Apple silicon, where
  each system function a program links to makes it start later. It looks the
  functions up when they're first called, and has the memory most programs need.
  A table of addresses makes turbofuck start later too.
- `tests/random_programs.rs` compares the engine with an interpreter that takes
  no shortcuts. A new shortcut in the engine needs random programs that use it.
- `tests/programs/` holds other people's programs under their own licenses. Keep
  them unchanged.

## Benchmarks

[Goals, evidence and instructions](tests/benchmarks/README.md) track the standard,
heavy and short programs. Update the relevant goal when a measurement changes
it. Keep JIT and non-JIT comparisons separate and identify the measured commit.
The manifests list the programs and inputs. Run
`python3 -B tests/benchmarks/report.py` to regenerate the catalog, tables, charts
and README summaries, then `python3 -B tests/benchmarks/test_run.py` to check them.

<!-- playbook:begin -->
## How work lands here

> Managed by [dsretenovic/playbook](https://github.com/dsretenovic/playbook) v1. Change it there, not here; `playbook sync` brings this section back in line.

The facts about this repo live in `.github/playbook.toml`. Everything in this section is the same in every repo that follows the playbook.

### Every change

1. **Start from an issue.** Reuse the issue that describes the change, or create one assigned to `dsretenovic` with at least one label. Its title starts with a capital letter, or `playbook start` refuses it.
2. **Work in your own worktree.** Run `playbook start <issue>`: it creates `~/Developer/.worktrees/turbofuck/<issue>-<slug>` on branch `dev/dsretenovic/<issue>-<slug>`, based on the latest `main`. Work only there. Another session may be working at the same time, so never edit the primary checkout; it stays on `main` and only moves with `git pull`.
3. **Commit and push** each finished slice to that branch, without pausing for confirmation.
4. **Open the PR** with `gh pr create --base main`. Its title follows the PR title style below. Put `Closes #<issue>` in the body when the PR fully resolves the issue.
5. **Land it with `playbook finish`.** It waits for the required checks, merges `main` into the branch if `main` has moved on, squash-merges, removes the worktree and the branch, pulls `main`, and confirms the issue is closed. If a check fails, fix it on the branch and run `playbook finish` again.

Sessions that don't change this repo's files (reading, planning, answering questions, running its tools) need no issue and no worktree.

**Never** commit or push to `main` (hooks and a GitHub ruleset refuse it), rebase a branch that's already pushed, or force-push. To catch up with `main`, merge it into your branch.

**Commit style:** start with a lowercase verb that says what the change does, then plain words, with no `feat:`-style prefix and no full stop. Names keep their capitals: `fix Windows installer replacement`, `add opt-in global leaderboard`.

**PR title style:** the same words with a capital first letter: `Fix Windows installer replacement`. The `playbook / title` check rejects titles that break this. A PR title doesn't become the commit: `playbook finish` gives the squash commit on `main` the commit style, so don't use GitHub's merge button.

**Without the `playbook` command** (a cloud session, a fresh machine), do the same by hand:

- start: `git fetch origin`, then `git worktree add -b dev/dsretenovic/<issue>-<slug> ~/Developer/.worktrees/turbofuck/<issue>-<slug> origin/main` (a cloud session is already isolated, so a branch from `origin/main` is enough)
- finish: `gh pr checks --watch --required`, then `gh pr merge --squash --subject "<the PR title with a lowercase first letter> (#<PR number>)"`; once the PR shows `MERGED`, `git worktree remove <path>`, `git branch -D <branch>` (`-d` refuses, because squash commits aren't ancestors of `main`) and `git pull --ff-only` in the primary checkout

### Command-line tools

A command-line tool here follows the [Command Line Interface Guidelines](https://clig.dev) and the playbook's [rules for command-line tools](https://github.com/dsretenovic/playbook#how-command-line-tools-behave), in short:

- `-h`/`--help` print the help, which describes the tool with the repo's GitHub description written as a sentence (a capital first letter and a full stop), and `-V`/`--version` print exactly `<name> <version>`, both to stdout with exit 0. Every tool also takes `help [<command>]` and `version`, even one whose arguments are data: `./help` reaches a file with that name.
- A wrong command, option or value prints a message to stderr and exits 2. A command that ran and failed exits 1.
- Started with no arguments at all, the tool does its default job. If something that job needs isn't set up yet (a token, a terminal), it prints the help plus one line saying what's missing, and exits 0. An explicit command still fails when its requirements are missing; an existing config that can't be read is an error either way.
- Help uses the colors of Python 3.14's `argparse`, only in a terminal, and none with `NO_COLOR`, `TERM=dumb` or `--no-color`.
- Arguments are parsed by the language's standard parser (`argparse`, `clap`, `System.CommandLine`), never by hand.
- `update` (alias `upgrade`) moves to the latest release through whatever installed the tool: `brew upgrade`, `winget upgrade`, `cargo install`, `dotnet tool update`, `uv tool upgrade`, `pipx upgrade`, `pip install --upgrade`, or the release's own installer.
- Every release PR checks these rules against the real binaries on all six platforms, so a release that breaks them doesn't ship.

### Releasing

This repo is published: other people install it.

- `playbook release patch|minor|major` opens a PR that only bumps the version; nobody types a version number. The first release is always 1.0.0, and every later one is exactly the next patch, minor or major.
- That PR builds and smoke-tests every release file on all six platforms. Landing it with `playbook finish` tags the release, publishes it on GitHub Releases and updates the Homebrew tap, the one-line installers and crates.io.
- The new version is out a few minutes later, once the run on `main` has updated its channels. If the tool is installed on this machine (macbook-setup's `Brewfile` lists it), update it here too: run `brew upgrade dsretenovic/tap/turbofuck`, then check that it reports the new version.
- A published release is locked. A broken one is never fixed in place; ship the next patch.
- If a channel fails (an expired token, a WinGet outage), fix the cause, then run `gh workflow run playbook.yml --ref main`. A manual run whose version matches the latest release updates only its channels, from the files already published.
<!-- playbook:end -->
