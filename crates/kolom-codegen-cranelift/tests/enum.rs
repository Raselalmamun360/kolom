//! Native enum construction, matching, payload ownership, and formatting.

mod harness;
use harness::{assert_matches_reference, run};

#[test]
fn golden_51_enum_match() {
    assert_matches_reference("51_enum_match");
}

#[test]
fn golden_59_enum_in_struct() {
    assert_matches_reference("59_enum_in_struct");
}

#[test]
fn match_statement_binds_payload_and_falls_through() {
    let src = r#"
এনাম ফল { কিছু(সংখ্যা), খালি }

ফাংশন ফল_সংখ্যা(ফল f) -> সংখ্যা {
    ধরি আউট = ০
    মিলাও f {
        কিছু(n) => { আউট = n },
        খালি => { আউট = ১ },
    }
    রিটার্ন আউট
}

অ্যাপ {
    লেখো(ফল_সংখ্যা(কিছু(৪২)))
    লেখো(ফল_সংখ্যা(খালি()))
}
"#;

    assert_eq!(run("enum_match_statement", src), "42\n1\n");
}
