# Benchmark programs

The links open the upstream files. Empty input means immediate EOF. For programs that run indefinitely, the last column gives the number of output bytes to compare.

[Standard](#standard) · [Heavy](#heavy) · [Short](#short) · [How to run](README.md#run-the-benchmarks)

## Standard

15 programs.

| Program | Source | Input | Output limit |
| --- | --- | --- | ---: |
| Collatz | [Collatz.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Collatz.b) | [Collatz.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Collatz.in) | — |
| Counter | [Counter.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Counter.b) | Empty | — |
| EasyOpt | [EasyOpt.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/EasyOpt.b) | Empty | — |
| Factor | [Factor.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Factor.b) | [Factor.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Factor.in) | — |
| Hanoi | [Hanoi.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Hanoi.b) | Empty | — |
| Life | [Life.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Life.b) | [Life.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Life.in) | — |
| Long | [Long.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Long.b) | Empty | — |
| Mandelbrot | [Mandelbrot.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Mandelbrot.b) | Empty | — |
| Prime8 | [Prime8.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Prime8.b) | [Prime8.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Prime8.in) | — |
| SelfInt | [SelfInt.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/SelfInt.b) | [SelfInt.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/SelfInt.in) | — |
| Sudoku | [Sudoku.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Sudoku.b) | [Sudoku.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/Sudoku.in) | — |
| awib-0.4 | [awib-0.4.b](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/awib-0.4.b) | [awib-0.4.in](https://github.com/void-hoge/bropt/blob/5dd8ba8d0b34b7e3bff1a0aced1964c5b7cafcd9/benches/awib-0.4.in) | — |
| go2bf-binary_tree | [binary_tree.b](https://github.com/sreekotay/bffsree/blob/38f0eef78978193da9fa985965379e8dbf4a2d9b/comparison/programs/binary_tree.b) | Empty | — |
| go2bf-fib | [fib.b](https://github.com/sreekotay/bffsree/blob/38f0eef78978193da9fa985965379e8dbf4a2d9b/comparison/programs/fib.b) | Empty | — |
| go2bf-mandelbrot | [mandelbrot.b](https://github.com/sreekotay/bffsree/blob/38f0eef78978193da9fa985965379e8dbf4a2d9b/comparison/programs/mandelbrot.b) | Empty | — |

[↑ Back to programs](#benchmark-programs)

## Heavy

36 programs.

| Program | Source | Input | Output limit |
| --- | --- | --- | ---: |
| 3c1u-factor | [factor.bf](https://github.com/3c1u/bf-rs/blob/cdce5dc2032db2a86d85de99a596e31c13f02c0d/examples/factor.bf) | [3c1u-factor](prepare.py) | — |
| cristofani-bsort | [bsort.b](https://brainfuck.org/bsort.b) | [cristofani-bsort](prepare.py) | — |
| cristofani-dbf2c | [dbf2c.b](https://brainfuck.org/dbf2c.b) | [Hanoi.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Hanoi.b) | — |
| cristofani-dvorak | [dvorak.b](https://brainfuck.org/dvorak.b) | [text](prepare.py) | — |
| cristofani-e | [e.b](https://brainfuck.org/e.b) | Empty | 700 |
| cristofani-factorial | [factorial.b](https://brainfuck.org/factorial.b) | Empty | 30000 |
| cristofani-factorial2 | [factorial2.b](https://brainfuck.org/factorial2.b) | Empty | 60000 |
| cristofani-fib | [fib.b](https://brainfuck.org/fib.b) | Empty | 2000000 |
| cristofani-golden | [golden.b](https://brainfuck.org/golden.b) | Empty | 700 |
| cristofani-isort | [isort.b](https://brainfuck.org/isort.b) | [cristofani-isort](prepare.py) | — |
| cristofani-linesort | [linesort.b](https://brainfuck.org/linesort.b) | [cristofani-linesort](prepare.py) | — |
| cristofani-qsort | [qsort.b](https://brainfuck.org/qsort.b) | [cristofani-qsort](prepare.py) | — |
| cristofani-random | [random.b](https://brainfuck.org/random.b) | Empty | 200 |
| cristofani-rot13 | [rot13.b](https://brainfuck.org/rot13.b) | [text](prepare.py) | — |
| cristofani-squares2 | [squares2.b](https://brainfuck.org/squares2.b) | Empty | 2000000 |
| cristofani-thuemorse | [thuemorse.b](https://brainfuck.org/thuemorse.b) | Empty | 4000000 |
| cristofani-wc | [wc.b](https://brainfuck.org/wc.b) | [text](prepare.py) | — |
| fabian-cgbfi | [cgbfi.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/interpreter/cgbfi.bf) | [Commands + !](https://brainfuck.org/squares.b) | — |
| fabian-e | [e.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/math/e.bf) | Empty | 700 |
| fabian-fib | [fib.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/math/fib.bf) | Empty | 2000000 |
| fabian-insertionsort | [insertionsort.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/sort/insertionsort.bf) | [fabian-insertionsort](prepare.py) | — |
| fabian-mandelbrot-huge | [mandelbrot-huge.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/mandelbrot/mandelbrot-huge.bf) | Empty | — |
| fabian-mandelbrot-opt | [mandelbrot-opt.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/mandelbrot/mandelbrot-opt.bf) | Empty | — |
| fabian-mandelbrot-tiny | [mandelbrot-tiny.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/mandelbrot/mandelbrot-tiny.bf) | Empty | — |
| fabian-mandelbrot-titannic | [mandelbrot-titannic.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/mandelbrot/mandelbrot-titannic.bf) | Empty | 8192 |
| pablojorge-random | [random.bf](https://github.com/pablojorge/brainfuck/blob/153924714ae5e569ec39dcf0c0a5b5ae33600cc6/programs/random.bf) | Empty | 200 |
| rdebath-Mandelbrot-extreme | [Mandelbrot-extreme.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Mandelbrot-extreme.b) | Empty | 16384 |
| rdebath-Mandelbrot-r64 | [Mandelbrot-r64.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Mandelbrot-r64.b) | Empty | — |
| rdebath-Mandelbrot-tiny | [Mandelbrot-tiny.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Mandelbrot-tiny.b) | Empty | — |
| rdebath-Prime-orig | [Prime-orig.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Prime-orig.b) | [rdebath-Prime-orig](prepare.py) | — |
| rdebath-Zozotez | [Zozotez.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Zozotez.b) | [Zozotez.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Zozotez.in) | — |
| rdebath-al-count-1 | [al-count-1.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/al-count-1.b) | Empty | — |
| rdebath-al-count-3 | [al-count-3.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/al-count-3.b) | Empty | — |
| sange-bfcl | [bfcl.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/bfcl.bf) | [Mandelbrot.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Mandelbrot.b) | — |
| sange-bfi446 | [bfi446.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/bfi446.b) | [Commands + !](https://brainfuck.org/squares.b) | — |
| sange-htmlconv | [htmlconv.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/htmlconv.bf) | [text](prepare.py) | — |

[↑ Back to programs](#benchmark-programs)

## Short

132 programs.

| Program | Source | Input | Output limit |
| --- | --- | --- | ---: |
| 3c1u-bench | [bench.bf](https://github.com/3c1u/bf-rs/blob/cdce5dc2032db2a86d85de99a596e31c13f02c0d/examples/bench.bf) | Empty | — |
| cristofani-392quine | [392quine.b](https://brainfuck.org/392quine.b) | Empty | — |
| cristofani-400quine | [400quine.b](https://brainfuck.org/400quine.b) | Empty | — |
| cristofani-chessboard | [chessboard.b](https://brainfuck.org/chessboard.b) | [cristofani-chessboard](prepare.py) | — |
| cristofani-dquine | [dquine.b](https://brainfuck.org/dquine.b) | Empty | — |
| cristofani-head | [head.b](https://brainfuck.org/head.b) | [text](prepare.py) | — |
| cristofani-jabh | [jabh.b](https://brainfuck.org/jabh.b) | Empty | — |
| cristofani-life | [life.b](https://brainfuck.org/life.b) | [cristofani-life](prepare.py) | — |
| cristofani-sierpinski | [sierpinski.b](https://brainfuck.org/sierpinski.b) | Empty | — |
| cristofani-squares | [squares.b](https://brainfuck.org/squares.b) | Empty | — |
| cristofani-tictactoe | [tictactoe.b](https://brainfuck.org/tictactoe.b) | [cristofani-tictactoe](prepare.py) | — |
| cristofani-xmastree | [xmastree.b](https://brainfuck.org/xmastree.b) | [cristofani-xmastree](prepare.py) | — |
| fabian-abc | [abc.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/math/abc.bf) | [fabian-abc](prepare.py) | — |
| fabian-asciiart | [asciiart.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/asciiart/asciiart.bf) | [fabian-asciiart](prepare.py) | — |
| fabian-awib | [awib.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/compiler/awib.bf) | [Mandelbrot.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Mandelbrot.b) | — |
| fabian-bench-2 | [bench-2.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/bench/bench-2.bf) | Empty | — |
| fabian-busy-beaver | [busy-beaver.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/busy-beaver.bf) | Empty | — |
| fabian-cat-3 | [cat-3.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/cat-3.bf) | [text](prepare.py) | — |
| fabian-cell-size-4 | [cell-size-4.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/cell-size-4.bf) | Empty | — |
| fabian-cell-size-5 | [cell-size-5.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/cell-size-5.bf) | Empty | — |
| fabian-hanoi-opt | [hanoi-opt.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/hanoi-opt.bf) | Empty | — |
| fabian-hello | [hello.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/hello.bf) | Empty | — |
| fabian-hello-short | [hello-short.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/hello-short.bf) | Empty | — |
| fabian-order | [order.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/order.bf) | [fabian-order](prepare.py) | — |
| fabian-packbits | [packbits.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/packbits.bf) | Empty | — |
| fabian-password-vault | [password-vault.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/password-vault.bf) | Empty | — |
| fabian-power | [power.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/math/power.bf) | Empty | — |
| fabian-prttab | [prttab.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/bench/prttab.bf) | Empty | — |
| fabian-quine-540 | [quine-540.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/quine/quine-540.bf) | Empty | — |
| fabian-squares | [squares.bf](https://github.com/fabianishere/brainfuck/blob/71c0e0cac45fbfa0cdda4658a075c1a65d5fe736/examples/math/squares.bf) | Empty | — |
| frerich-bottles-101 | [bottles-101.b](https://github.com/frerich/brainfuck/blob/eb3db93651b31701cf767d70b45723e45f395cef/samples/bottles-101.b) | Empty | — |
| frerich-hello | [hello.bf](https://github.com/frerich/brainfuck/blob/eb3db93651b31701cf767d70b45723e45f395cef/samples/hello.bf) | Empty | — |
| lukad-loops | [loops.bf](https://github.com/lukad/rbf/blob/f07149675c6e59e82cd2b8276b3c57e8f0c92a9f/librbf/benches/programs/loops.bf) | Empty | — |
| lukad-mulrun | [mulrun.bf](https://github.com/lukad/rbf/blob/f07149675c6e59e82cd2b8276b3c57e8f0c92a9f/librbf/benches/programs/mulrun.bf) | Empty | — |
| lukad-scan | [scan.bf](https://github.com/lukad/rbf/blob/f07149675c6e59e82cd2b8276b3c57e8f0c92a9f/librbf/benches/programs/scan.bf) | Empty | — |
| lukad-writes | [writes.bf](https://github.com/lukad/rbf/blob/f07149675c6e59e82cd2b8276b3c57e8f0c92a9f/librbf/benches/programs/writes.bf) | Empty | — |
| lukad-writes_nl | [writes_nl.bf](https://github.com/lukad/rbf/blob/f07149675c6e59e82cd2b8276b3c57e8f0c92a9f/librbf/benches/programs/writes_nl.bf) | Empty | — |
| pablojorge-bizzfuzz | [bizzfuzz.bf](https://github.com/pablojorge/brainfuck/blob/153924714ae5e569ec39dcf0c0a5b5ae33600cc6/programs/bizzfuzz.bf) | Empty | — |
| pablojorge-test | [test.bf](https://github.com/pablojorge/brainfuck/blob/153924714ae5e569ec39dcf0c0a5b5ae33600cc6/cpp/test.bf) | Empty | — |
| rdebath-Beer | [Beer.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Beer.b) | Empty | — |
| rdebath-Bench | [Bench.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Bench.b) | Empty | — |
| rdebath-BusyBeaver | [BusyBeaver.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/BusyBeaver.b) | Empty | — |
| rdebath-Cellsize | [Cellsize.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Cellsize.b) | Empty | — |
| rdebath-Cellsize2 | [Cellsize2.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Cellsize2.b) | Empty | — |
| rdebath-Cellsize3 | [Cellsize3.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Cellsize3.b) | Empty | — |
| rdebath-Cellsize4 | [Cellsize4.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Cellsize4.b) | Empty | — |
| rdebath-Cellsize5 | [Cellsize5.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Cellsize5.b) | Empty | — |
| rdebath-Endtest | [Endtest.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Endtest.b) | [Endtest.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Endtest.in) | — |
| rdebath-Euler1 | [Euler1.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Euler1.b) | Empty | — |
| rdebath-Euler1-orig | [Euler1-orig.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Euler1-orig.b) | Empty | — |
| rdebath-Euler5 | [Euler5.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Euler5.b) | Empty | — |
| rdebath-Euler5-orig | [Euler5-orig.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Euler5-orig.b) | Empty | — |
| rdebath-Golden | [Golden.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Golden.b) | Empty | — |
| rdebath-Hello | [Hello.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Hello.b) | Empty | — |
| rdebath-Hello2 | [Hello2.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Hello2.b) | Empty | — |
| rdebath-Kiloseconds | [Kiloseconds.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Kiloseconds.b) | Empty | — |
| rdebath-LostKng | [LostKng.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/LostKng.b) | [LostKng.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/LostKng.in) | — |
| rdebath-OptimTease | [OptimTease.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/OptimTease.b) | [OptimTease.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/OptimTease.in) | — |
| rdebath-PIdigits | [PIdigits.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/PIdigits.b) | [rdebath-PIdigits](prepare.py) | — |
| rdebath-PIdigits-orig | [PIdigits-orig.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/PIdigits-orig.b) | Empty | — |
| rdebath-Precalc | [Precalc.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Precalc.b) | Empty | — |
| rdebath-PrecalcBreak | [PrecalcBreak.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/PrecalcBreak.b) | Empty | — |
| rdebath-Prime2 | [Prime2.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Prime2.b) | [Prime2.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Prime2.in) | — |
| rdebath-Prttab | [Prttab.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Prttab.b) | Empty | — |
| rdebath-Skiploop | [Skiploop.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Skiploop.b) | Empty | — |
| rdebath-Sorry-needs-16 | [Sorry-needs-16.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Sorry-needs-16.b) | Empty | — |
| rdebath-Sorry-needs-32 | [Sorry-needs-32.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Sorry-needs-32.b) | Empty | — |
| rdebath-Tribit | [Tribit.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Tribit.b) | Empty | — |
| rdebath-al-count-0 | [al-count-0.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/al-count-0.b) | Empty | — |
| rdebath-bitwidth | [bitwidth.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/bitwidth.b) | Empty | — |
| rdebath-cell-max | [cell-max.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cell-max.b) | Empty | — |
| rdebath-cell-type | [cell-type.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cell-type.b) | Empty | — |
| rdebath-cells100k | [cells100k.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cells100k.b) | Empty | — |
| rdebath-cells30k | [cells30k.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cells30k.b) | Empty | — |
| rdebath-chess | [chess.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/chess.b) | Empty | — |
| rdebath-cristofd-30000 | [cristofd-30000.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cristofd-30000.b) | Empty | — |
| rdebath-cristofd-endtest | [cristofd-endtest.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cristofd-endtest.b) | [cristofd-endtest.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cristofd-endtest.in) | — |
| rdebath-cristofd-misctest | [cristofd-misctest.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/cristofd-misctest.b) | Empty | — |
| rdebath-div10 | [div10.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/umueller/src/div10.b) | Empty | — |
| rdebath-fibint | [fibint.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/fibint.b) | Empty | — |
| rdebath-hellbox-103 | [hellbox-103.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/extras/hellbox-103.b) | Empty | — |
| rdebath-hello_ | [hello.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/umueller/src/hello.b) | Empty | — |
| rdebath-md5.gw | [md5.gw.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/extras/md5.gw.b) | Empty | — |
| rdebath-md5.hw | [md5.hw.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/extras/md5.hw.b) | Empty | — |
| rdebath-mul10 | [mul10.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/umueller/src/mul10.b) | Empty | — |
| rdebath-numwarp | [numwarp.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/numwarp.b) | [numwarp.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/numwarp.in) | — |
| rdebath-oobrain | [oobrain.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/oobrain.b) | Empty | — |
| rdebath-squaresums | [squaresums.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/squaresums.b) | Empty | — |
| rdebath-too-slow | [too-slow.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/too-slow.b) | Empty | — |
| rdebath-txtbf | [txtbf.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/extras/txtbf.b) | [rdebath-txtbf](prepare.py) | — |
| rdebath-utm | [utm.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/utm.b) | [utm.in](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/utm.in) | — |
| rdebath-varia | [varia.b](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/umueller/src/varia.b) | Empty | — |
| sange-196 | [196.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/196.b) | [sange-196](prepare.py) | — |
| sange-196-commented | [196-commented.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/196-commented.b) | [sange-196-commented](prepare.py) | — |
| sange-2d_table | [2d_table.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/2d_table.bf) | Empty | — |
| sange-666 | [666.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/666.b) | Empty | — |
| sange-99botles | [99botles.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/99botles.bf) | Empty | — |
| sange-BFI | [BFI.BF](https://esoteric.sange.fi/brainfuck/bf-source/prog/BFI.BF) | [Commands + !](https://github.com/rdebath/Brainfuck/blob/525d346c006ea30dfc847ae3b32ed44d44fa9925/testing/Hello.b) | — |
| sange-HELLOUM | [HELLOUM.BF](https://esoteric.sange.fi/brainfuck/bf-source/prog/HELLOUM.BF) | Empty | — |
| sange-PI16 | [PI16.BF](https://esoteric.sange.fi/brainfuck/bf-source/prog/PI16.BF) | Empty | — |
| sange-QUINEBF1 | [QUINEBF1.BF](https://esoteric.sange.fi/brainfuck/bf-source/quine/QUINEBF1.BF) | Empty | — |
| sange-QUINEBF2 | [QUINEBF2.BF](https://esoteric.sange.fi/brainfuck/bf-source/quine/QUINEBF2.BF) | Empty | — |
| sange-QUINEBF3 | [QUINEBF3.BF](https://esoteric.sange.fi/brainfuck/bf-source/quine/QUINEBF3.BF) | Empty | — |
| sange-beer | [beer.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/beer.b) | Empty | — |
| sange-bockbeer | [bockbeer.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/bockbeer.b) | Empty | — |
| sange-cat | [cat.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/cat.b) | [text](prepare.py) | — |
| sange-cat2 | [cat2.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/cat2.b) | [text](prepare.py) | — |
| sange-char | [char.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/char.bf) | Empty | — |
| sange-css-brainfuck | [css-brainfuck.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/css-brainfuck.bf) | Empty | — |
| sange-fibo7 | [fibo7.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/fibo7.b) | Empty | — |
| sange-gameoflife | [gameoflife.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/gameoflife.b) | [sange-gameoflife](prepare.py) | — |
| sange-hanoi | [hanoi.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/hanoi.bf) | Empty | — |
| sange-hello2 | [hello2.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/hello2.b) | Empty | — |
| sange-hello3 | [hello3.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/hello3.b) | Empty | — |
| sange-hello_world | [hello_world.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/hello_world.b) | Empty | — |
| sange-hellom | [hellom.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/hellom.bf) | Empty | — |
| sange-jb-quine | [jb-quine.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/jb-quine.b) | Empty | — |
| sange-mul | [mul.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/mul.b) | Empty | — |
| sange-numwarp | [numwarp.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/numwarp.b) | [sange-numwarp](prepare.py) | — |
| sange-oobrain | [oobrain.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/oobrain.b) | Empty | — |
| sange-quine-bock | [quine-bock.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/quine-bock.b) | Empty | — |
| sange-quine410 | [quine410.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/quine410.b) | Empty | — |
| sange-quine414 | [quine414.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/quine414.b) | Empty | — |
| sange-quine505 | [quine505.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/quine505.b) | Empty | — |
| sange-quinebf | [quinebf.bf](https://esoteric.sange.fi/brainfuck/bf-source/quine/quinebf.bf) | Empty | — |
| sange-rev | [rev.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/rev.b) | [text](prepare.py) | — |
| sange-ryan-beer | [ryan-beer.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/ryan-beer.bf) | Empty | — |
| sange-ryanquine | [ryanquine.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/ryanquine.b) | Empty | — |
| sange-selfportrait | [selfportrait.b](https://esoteric.sange.fi/brainfuck/bf-source/quine/selfportrait.b) | Empty | — |
| sange-triangle | [triangle.bf](https://esoteric.sange.fi/brainfuck/bf-source/prog/triangle.bf) | Empty | — |
| sange-varia | [varia.b](https://esoteric.sange.fi/brainfuck/bf-source/src-bf/varia.b) | Empty | — |
| sange-yapi | [yapi.b](https://esoteric.sange.fi/brainfuck/bf-source/prog/yapi.b) | Empty | — |

[↑ Back to programs](#benchmark-programs)
