#!/bin/sh
# Build the non-JIT roster in an isolated benchmark directory.
set -eu
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
revision=$(git -C "$repo" rev-parse --verify "${2:-HEAD}^{commit}")
python3 -B "$here/prepare.py" "$1" --interpreters
bench=$(cd "$1" && pwd)
bin="$bench/bin"
mkdir -p "$bin"
# Refuse to mix two builds in the same directory.
mkdir "$bench/candidate"
git -C "$repo" archive -o "$bench/candidate.tar" "$revision"
tar -xf "$bench/candidate.tar" -C "$bench/candidate"
export CARGO_TARGET_DIR="$bench/target"
(
    cd "$bench/candidate"
    cargo build --release --locked --bin turbofuck
    cp "$CARGO_TARGET_DIR/release/turbofuck" "$bin/"
)
printf '%s\n' "$revision" > "$bench/revision"

cd "$bench/sources"
for name in bropt brust bfrs rbf bfit mdl; do
    (
        cd "$name"
        if [ "$name" = bropt ] && [ "$(uname -s)" = Darwin ]; then
            export PYO3_PYTHON=/usr/bin/python3
            export RUSTFLAGS="-C link-arg=-undefined -C link-arg=dynamic_lookup"
        fi
        cargo build --release --locked
        executable=$name
        if [ "$name" = mdl ]; then executable=brainfuck-interpreter; fi
        cp "$CARGO_TARGET_DIR/release/$executable" "$bin/$name"
    )
done

cc -O3 -DNDEBUG -DBF_FAST -march=native bffsree/main.c -o "$bin/bffsree"
cc -O3 -DNDEBUG -std=gnu99 -march=native bfi/src/*.c -o "$bin/bfi"
c++ -O3 -std=c++17 brainforked/*.cpp -o "$bin/brainforked"
c++ -O3 -DNDEBUG -std=c++23 -march=native bf-cpp/src/standalone/main.cpp \
    bf-cpp/src/brainfuck/*.cpp -o "$bin/bf-cpp"
(
    cd rdebath/bf2any
    cc -O3 -fwrapv bf2run.c bf2any.c bf2loop.c bf2const.c -o "$bin/bf2run"
)
(
    cd rdebath/tritium
    cc -O3 -fwrapv -w -DCNF -DPD_GMP -DDISABLE_DYNASM -DDISABLE_TCCLIB -DDISABLE_GNULIGHTNING \
        -DDISABLE_DLOPEN '-DVERSION="525d346"' ./*.c -o "$bin/tritium"
)
cc -O3 -std=c11 "$here/naive.c" -o "$bin/naive-c"
