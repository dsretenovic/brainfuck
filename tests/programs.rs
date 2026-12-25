//! Programs that other people wrote, run by the built `turbofuck`.
//!
//! What they should print is worked out here or comes from their authors, never
//! from an interpreter. Their sources and licenses are in programs/README.md.

mod common;

use common::turbofuck;

/// What a program prints when it finishes without a complaint.
fn output(program: &str, options: &[&str], input: impl AsRef<[u8]>) -> String {
    let path = format!("tests/programs/{program}.b");
    let output = turbofuck(&[options, &[&path]].concat(), input.as_ref());
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{program}: {output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn squares() {
    let squares: String = (0..=100).map(|n| format!("{}\n", n * n)).collect();
    assert_eq!(output("cristofani/squares", &[], ""), squares);
}

#[test]
fn sierpinski_triangle() {
    // A star for every odd number in Pascal's triangle.
    let row = |n: usize| {
        let odd = |k: usize| if k & (n - k) == 0 { "*" } else { " " };
        let numbers: Vec<&str> = (0..=n).map(odd).collect();
        format!("{}{}\n", " ".repeat(31 - n), numbers.join(" "))
    };
    let triangle: String = (0..32).map(row).collect();
    assert_eq!(output("cristofani/sierpinski", &[], ""), triangle);
}

#[test]
fn rot13_nests_its_loops_more_than_100_deep() {
    let text = "The quick brown fox jumps over the lazy dog.\n~mlk zyx";
    let turned: String = text
        .chars()
        .map(|letter| match letter {
            'a'..='m' | 'A'..='M' => (letter as u8 + 13) as char,
            'n'..='z' | 'N'..='Z' => (letter as u8 - 13) as char,
            _ => letter,
        })
        .collect();
    assert_eq!(output("cristofani/rot13", &[], text), turned);
    assert_eq!(output("cristofani/rot13", &[], turned), text);
}

#[test]
fn word_count() {
    let text = "Lines, words\nand  bytes,\n\nthe way wc counts them.\n";
    let counts = format!(
        "\t{}\t{}\t{}\n",
        text.matches('\n').count(),
        text.split_whitespace().count(),
        text.len()
    );
    assert_eq!(output("cristofani/wc", &[], text), counts);
}

#[test]
fn collatz_steps() {
    let steps = |mut number: u64| {
        let mut steps = 0;
        while number > 1 {
            number = if number.is_multiple_of(2) {
                number / 2
            } else {
                3 * number + 1
            };
            steps += 1;
        }
        steps
    };
    let numbers = [1, 2, 3, 27, 97, 871, 837_799, 989_345_275_647];
    let input: String = numbers.map(|number| format!("{number}\n")).concat();
    let counts = numbers.map(|number| format!("{}\n", steps(number)));
    assert_eq!(output("cristofani/collatz", &[], input), counts.concat());
}

#[test]
fn insertion_sort() {
    let mut bytes = b"The bytes of this sentence, in order.".to_vec();
    let sorted = output("cristofani/isort", &[], &bytes);
    bytes.sort_unstable();
    assert_eq!(sorted.as_bytes(), bytes);
}

#[test]
fn an_interpreter_written_in_brainfuck() {
    // It runs the program before the `!` on the input after it.
    let fixture = include_str!("fixtures/2020-post.bf");
    assert_eq!(
        output("cristofani/dbfi", &[], format!("{fixture}!")),
        include_str!("fixtures/2020-post.stdout")
    );
    assert_eq!(output("cristofani/dbfi", &[], ",[.,]!A copy."), "A copy.");
}

#[test]
fn checks_for_common_mistakes_in_interpreters() {
    assert_eq!(output("debath/Hello2", &[], ""), "Hello World!\n");
    assert_eq!(output("cristofani/tests-obscure", &[], ""), "H\n");
}

#[test]
fn descriptions_of_a_line_feed_and_the_end_of_input() {
    for (eof, letters, name) in [
        ("0", "LB", "Zero"),
        ("-1", "LA", "0xFF"),
        ("unchanged", "LK", "Leave"),
    ] {
        let options = ["--eof", eof];
        assert_eq!(
            output("cristofani/tests-input", &options, "\n"),
            format!("{letters}\n{letters}\n")
        );
        assert_eq!(
            output("debath/Endtest", &options, "\n"),
            format!("<NL>\n{name}\n")
        );
    }
}

#[test]
fn descriptions_of_the_cells() {
    for (bits, largest) in [("8", "255"), ("16", "65535"), ("32", "LARGE")] {
        let options = ["--cell-bits", bits];
        assert_eq!(
            output("debath/cell-type", &options, ""),
            format!("{bits} bit cells\n")
        );
        assert_eq!(
            output("debath/cell-max", &options, ""),
            format!("{largest}\n")
        );
    }
}

#[test]
fn programs_that_need_many_cells() {
    assert_eq!(output("cristofani/tests-cell-30000", &[], ""), "#\n");
    assert_eq!(output("debath/cells30k", &[], ""), "OK\n");
    assert_eq!(output("debath/cells100k", &[], ""), "OK\n");
}

#[test]
fn measurements_of_the_tape() {
    // Each prints a character for every cell it reaches, then leaves the tape.
    for (program, cells) in [("tests-left", 0), ("tests-right", 1233)] {
        let path = format!("tests/programs/cristofani/{program}.b");
        let output = turbofuck(&["--tape", "1234", &path], b"");
        assert_eq!(output.status.code(), Some(1), "{program}");
        assert_eq!(output.stdout.len(), cells, "{program}");
    }
}
