mod harness;
use harness::run;

#[test]
fn tuple_values_return_index_display_and_array_drop() {
    let src = r#"
ফাংশন জোড়া(সংখ্যা n, লেখা নাম) -> (সংখ্যা, লেখা) {
    রিটার্ন (n, নাম)
}

অ্যাপ {
    ধরি জোড়া১ = জোড়া(৭, "সাত")
    লেখো(জোড়া১)
    লেখো(জোড়া১.০)
    লেখো(জোড়া১.১)

    ধরি নেস্টেড = (জোড়া১, সত্য)
    লেখো(নেস্টেড)

    ধরি জোড়াগুলো = [জোড়া১, জোড়া(৮, "আট")]
    লেখো(জোড়াগুলো[১].১)
    লেখো(জোড়াগুলো)
}
"#;

    assert_eq!(
        run("tuple_values", src),
        "(7, সাত)\n7\nসাত\n((7, সাত), সত্য)\nআট\n[(7, সাত), (8, আট)]\n"
    );
}

#[test]
fn tuple_index_out_of_bounds_is_rejected_by_sema() {
    let src = "অ্যাপ {\n    ধরি জোড়া = (১, ২)\n    লেখো(জোড়া.২)\n}\n";
    let (tokens, lex_errors) = kolom_lexer::lex(src);
    assert!(
        lex_errors.is_empty(),
        "unexpected lex errors: {lex_errors:?}"
    );
    let (prog, parse_errors) = kolom_syntax::parse(tokens);
    assert!(
        parse_errors.is_empty(),
        "unexpected parse errors: {parse_errors:?}"
    );

    let sema_errors = kolom_sema::analyze(&prog);
    assert!(
        sema_errors
            .iter()
            .any(|error| error.message.contains("টাপল ইন্ডেক্স 2 বাইরে")),
        "expected out-of-range tuple index diagnostic, got: {sema_errors:?}"
    );
}
