#[test]
fn collects_only_unbound_names_as_free_vars() {
    let src = r#"
ফাংশন পরীক্ষা(সংখ্যা প্যারামিটার) -> সংখ্যা {
    ধরি স্থানীয় = ১
    রিটার্ন প্যারামিটার + স্থানীয় + বাইরের
}
"#;
    let (tokens, lex_errors) = kolom_lexer::lex(src);
    assert!(lex_errors.is_empty(), "unexpected lex errors: {lex_errors:?}");
    let (prog, parse_errors) = kolom_syntax::parse(tokens);
    assert!(parse_errors.is_empty(), "unexpected parse errors: {parse_errors:?}");

    let (_, types) = kolom_sema::analyze_typed(&prog);
    let (_, _, free_vars) = types.funcs.get("পরীক্ষা").expect("missing function type");
    assert_eq!(free_vars, &vec!["বাইরের".to_string()]);
}
