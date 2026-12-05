use std::io::Write as _;
use std::process::ExitCode;

use kolom_lexer::{bn_num, format_error, lex};

mod editor;
mod stable_ast;

const VERSION: &str = "১.০.০";

const HELP: &str = "কলম — বাংলা প্রোগ্রামিং ভাষা

ব্যবহার:
  kolom চালাও <ফাইল.ক>    প্রোগ্রাম চালাও (ইন্টারপ্রিটেড)
  kolom run <file.k>     একই কাজ (ইংরেজি)
  kolom বিল্ড <ফাইল.ক>    নেটিভ এক্সিকিউটেবল তৈরি করো
  kolom build <file.k>   একই কাজ (ইংরেজি)
  kolom নতুন <নাম>       নতুন প্রকল্প তৈরি করো
  kolom new <name>       একই কাজ (ইংরেজি)
  kolom পাতা <ফাইল.ক>    বিল্ট-ইন এডিটর (লাইভ ত্রুটি + Ctrl+R চালাও)
  kolom edit <file.k>    একই কাজ (ইংরেজি)
  kolom কনসোল <ফাইল.ক>    নেটিভ কলম কনসোল উইন্ডোতে চালাও (বাংলা রেন্ডারিং ঠিকভাবে)
  kolom console <file.k>  একই কাজ (ইংরেজি)
  kolom যোগ <নাম> <git-url> --রেফ <tag>   নির্ভরতা যোগ করো (কলম.toml-এ)
  kolom add <name> <git-url> --ref <tag>  একই কাজ (ইংরেজি)
  kolom ইনস্টল            সব নির্ভরতা ফেচ করো (কলম.lock লেখে)
  kolom install           একই কাজ (ইংরেজি)
  kolom মুছো <নাম>         নির্ভরতা সরাও
  kolom remove <name>     একই কাজ (ইংরেজি)
  kolom টার্গেট           টার্গেট প্ল্যাটফর্ম তালিকা
  kolom lex <ফাইল.ক>     টোকেন ডিবাগ আউটপুট
  kolom ast <ফাইল.ক>     পার্স করা AST ডাম্প (ডিফারেনশিয়াল-টেস্টের জন্য)
  kolom সংস্করণ           সংস্করণ দেখাও
  kolom সাহায্য          এই সাহায্য
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("run") | Some("চালাও") => cmd_run(args.get(1), args.get(2..).unwrap_or(&[])),
        Some("build") | Some("বিল্ড") => {
            let rest: Vec<&String> = args[1..].iter().filter(|a| !a.starts_with("--")).collect();
            cmd_build(rest.first().copied(), rest.get(1).copied())
        }
        Some("new") | Some("নতুন") => cmd_new(args.get(1)),
        Some("edit") | Some("পাতা") => cmd_edit(args.get(1)),
        Some("console") | Some("কনসোল") => {
            cmd_console(args.get(1), args.get(2..).unwrap_or(&[]))
        }
        Some("add") | Some("যোগ") => cmd_add(&args[1..]),
        Some("install") | Some("ইনস্টল") => cmd_install(),
        Some("remove") | Some("মুছো") => cmd_remove(args.get(1)),
        Some("target") | Some("টার্গেট") => cmd_target(),
        Some("lex") => {
            let stable = args.iter().any(|a| a == "--stable");
            let file = args[1..].iter().find(|a| !a.starts_with("--"));
            cmd_lex(file, stable)
        }
        Some("ast") => {
            let stable = args.iter().any(|a| a == "--stable");
            let file = args[1..].iter().find(|a| !a.starts_with("--"));
            cmd_ast(file, stable)
        }
        Some("sema") => {
            let stable = args.iter().any(|a| a == "--stable");
            let file = args[1..].iter().find(|a| !a.starts_with("--"));
            cmd_sema(file, stable)
        }
        Some("version") | Some("--version") | Some("-V") | Some("সংস্করণ") => {
            println!("কলম {}", VERSION);
            ExitCode::SUCCESS
        }
        Some("help") | Some("--help") | Some("-h") | Some("সাহায্য") => {
            print!("{}", HELP);
            ExitCode::SUCCESS
        }
        _ => {
            eprint!("{}", HELP);
            if args.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn read_source(path: Option<&String>) -> Result<(String, String), ExitCode> {
    let path = match path {
        Some(p) => p,
        None => {
            eprintln!("ত্রুটি: ফাইলের পথ দাও — উদাহরণ: kolom চালাও main.ক");
            return Err(ExitCode::FAILURE);
        }
    };
    match std::fs::read_to_string(path) {
        Ok(src) => Ok((src, path.clone())),
        Err(e) => {
            let reason = if e.kind() == std::io::ErrorKind::InvalidData {
                "ফাইলটি UTF-8 এনকোডেড নয়".to_string()
            } else {
                format!("{}", e)
            };
            eprintln!("ত্রুটি: {}: {}", path, reason);
            Err(ExitCode::FAILURE)
        }
    }
}

fn print_diags(prefix: &str, file: &str, diags: &[kolom_lexer::Diagnostic]) {
    let mut err = std::io::stderr();
    let src = std::fs::read_to_string(file).unwrap_or_default();
    let lines: Vec<&str> = src.lines().collect();
    for d in diags {
        let _ = writeln!(
            err,
            "{}",
            format_error(prefix, file, d.line, d.col, &d.message)
        );
        let li = (d.line as usize).checked_sub(1);
        if let Some(li) = li {
            if li < lines.len() {
                let source_line = lines[li];
                let _ = writeln!(err);
                let _ = writeln!(err, "  {}", source_line);
                let caret_pad = " ".repeat((d.col as usize).saturating_sub(1));
                let _ = writeln!(err, "  {}^", caret_pad);
            }
        }
    }
}

fn display_file_name(file: &str) -> String {
    std::path::Path::new(file)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.to_string())
}

/// A recursive Kolom program (recursive functions, or a recursive এনাম
/// walked through `মিলাও`) overflows the default OS thread stack at a
/// surprisingly shallow depth — a few hundred frames in a release build,
/// far fewer in debug — because `kolom_interp`'s evaluator is a plain
/// recursive-descent walk with no depth limiting of its own. That is a
/// crash (undefined behavior on stack overflow, not a catchable panic), so
/// every plain interpreter invocation runs on a dedicated thread with a
/// much larger stack instead of the default. `Program` holds `Rc`s (not
/// `Send`), so `f` must build and consume it entirely inside its own
/// closure rather than one being passed in from the calling thread — see
/// the callers below.
///
/// Not applied to `কলম কনসোল`'s interpreter call (`kolom-runtime/src/
/// console.rs`) — that one runs intentionally on the UI thread so
/// `পড়ো_লাইন` can pump window messages inline, a harder constraint this
/// helper does not attempt to satisfy.
pub(crate) fn run_on_deep_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    const STACK_SIZE: usize = 512 * 1024 * 1024;
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(f)
        .expect("ইন্টারপ্রেটার থ্রেড শুরু করা যায়নি")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn cmd_run(path: Option<&String>, extra_args: &[String]) -> ExitCode {
    let path = path.cloned();
    let extra_args = extra_args.to_vec();
    run_on_deep_stack(move || {
        let (prog, _file, name) = match check_program(path.as_ref()) {
            Ok(x) => x,
            Err(c) => return c,
        };

        let stdout = std::io::stdout();
        let mut lock = stdout.lock();
        let mut host_extern = |name: &str, args: &[kolom_interp::Value]| {
            match (name, args) {
                ("kl_codegen_compile", [kolom_interp::Value::Txt(source)]) => {
                    compile_m6_source(source).map(|path| Some(kolom_interp::Value::Txt(path)))
                }
                ("kl_codegen_compile_ast", [ast]) => {
                    compile_m6_ast(ast).map(|path| Some(kolom_interp::Value::Txt(path)))
                }
                ("kl_codegen_compile", _) => {
                    Err("kl_codegen_compile expects one string".to_string())
                }
                ("kl_codegen_compile_ast", _) => Err(
                    "kl_codegen_compile_ast expects one parsed Program value".to_string(),
                ),
                _ => Ok(None),
            }
        };
        match kolom_interp::run_with_host_extern(&prog, &mut lock, extra_args, &mut host_extern) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "{}",
                    format_error("রানটাইম ত্রুটি", &name, e.line, e.col, &e.message)
                );
                ExitCode::FAILURE
            }
        }
    })
}

/// As `cmd_run`, but shows output in a native `কলম কনসোল` window instead of
/// the real terminal — terminals render Bengali reordering vowel signs
/// (কার) incorrectly (a fixed monospace-grid limitation shared by every
/// terminal emulator), while the console window shapes text with the same
/// USP10/Uniscribe path `ডিসপ্লে`/`টেক্সট` already use.
fn cmd_console(path: Option<&String>, extra_args: &[String]) -> ExitCode {
    let (prog, _file, _name) = match check_program(path) {
        Ok(x) => x,
        Err(c) => return c,
    };
    match kolom_runtime::console::run_console(&prog, extra_args.to_vec()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ত্রুটি: {}", e);
            ExitCode::FAILURE
        }
    }
}

use kolom_cli::resolve_user_modules;

fn check_program(
    path: Option<&String>,
) -> Result<(kolom_syntax::ast::Program, String, String), ExitCode> {
    let (src, file) = match read_source(path) {
        Ok(x) => x,
        Err(c) => return Err(c),
    };
    let name = display_file_name(&file);
    let main_dir = std::path::Path::new(&file)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let prog = match check_source(&src, &main_dir) {
        Ok(prog) => prog,
        Err(SourceCheckError::Diagnostics(diags)) => {
            print_diags("ত্রুটি", &name, &diags);
            return Err(ExitCode::FAILURE);
        }
        Err(SourceCheckError::Message(message)) => {
            eprintln!("ত্রুটি: {}", message);
            return Err(ExitCode::FAILURE);
        }
    };

    Ok((prog, file, name))
}

enum SourceCheckError {
    Diagnostics(Vec<kolom_lexer::Diagnostic>),
    Message(String),
}

fn check_source(
    src: &str,
    main_dir: &std::path::Path,
) -> Result<kolom_syntax::ast::Program, SourceCheckError> {
    let (tokens, lex_errs) = lex(src);
    if !lex_errs.is_empty() {
        return Err(SourceCheckError::Diagnostics(lex_errs));
    }

    let (mut prog, parse_errs) = kolom_syntax::parse(tokens);
    if !parse_errs.is_empty() {
        return Err(SourceCheckError::Diagnostics(parse_errs));
    }

    if let Err(e) = resolve_user_modules(&mut prog, &main_dir) {
        return Err(SourceCheckError::Message(e));
    }

    let sema_errs = kolom_sema::analyze(&prog);
    if !sema_errs.is_empty() {
        return Err(SourceCheckError::Diagnostics(sema_errs));
    }

    Ok(prog)
}

fn cmd_build(path: Option<&String>, target: Option<&String>) -> ExitCode {
    let target = target.map(|s| s.as_str()).unwrap_or("windows");
    let (prog, file, _name) = match check_program(path) {
        Ok(x) => x,
        Err(c) => return c,
    };

    let exe_name = match &prog.app {
        Some(app) => match &app.name {
            Some(n) => n.name.clone(),
            None => std::path::Path::new(&file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "app".into()),
        },
        None => "app".into(),
    };

    match build_program(&prog, &exe_name, target) {
        Ok(exe_path) => {
            println!("{}", exe_path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ত্রুটি: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn build_program(
    prog: &kolom_syntax::ast::Program,
    exe_name: &str,
    target: &str,
) -> Result<std::path::PathBuf, String> {
    let tgt = kolom_codegen_cranelift::Target::from_name(target)
        .ok_or_else(|| format!("'{}' টার্গেট সমর্থিত নয় (windows, linux, android)", target))?;
    let build_dir = std::env::temp_dir().join(format!("kolom-build-{}", std::process::id()));
    std::fs::create_dir_all(&build_dir).map_err(|e| format!("বিল্ড ফোল্ডার তৈরি করা যায়নি: {}", e))?;
    build_program_for_target(prog, exe_name, tgt, &build_dir)
}

fn build_program_for_target(
    prog: &kolom_syntax::ast::Program,
    exe_name: &str,
    target: kolom_codegen_cranelift::Target,
    build_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let obj_bytes = kolom_codegen_cranelift::emit_for(prog, target)?;
    let obj_path = build_dir.join("out.obj");
    std::fs::write(&obj_path, &obj_bytes).map_err(|e| format!("অবজেক্ট ফাইল লেখা যায়নি: {}", e))?;
    let exe_path = build_dir.join(format!("{}{}", exe_name, target.exe_suffix()));
    kolom_codegen_cranelift::link_executable_for(target, &obj_path, &exe_path)
        .map_err(|e| e.to_string())?;
    std::fs::remove_file(&obj_path)
        .map_err(|e| format!("অবজেক্ট ফাইল পরিষ্কার করা যায়নি: {}", e))?;
    Ok(exe_path)
}

fn compile_m6_source(source: &str) -> Result<String, String> {
    let main_dir = std::env::current_dir().map_err(|e| format!("বর্তমান ফোল্ডার পড়া যায়নি: {}", e))?;
    let prog = check_source(source, &main_dir).map_err(|error| match error {
        SourceCheckError::Diagnostics(diags) => diags
            .iter()
            .map(|d| format!("{}:{}: {}", d.line, d.col, d.message))
            .collect::<Vec<_>>()
            .join("\n"),
        SourceCheckError::Message(message) => message,
    })?;
    compile_m6_program(&prog)
}

fn compile_m6_ast(ast: &kolom_interp::Value) -> Result<String, String> {
    let prog = decode_m6_ast(ast)?;
    compile_m6_program(&prog)
}

fn decode_m6_ast(ast: &kolom_interp::Value) -> Result<kolom_syntax::ast::Program, String> {
    use kolom_syntax::ast::{
        AppDecl, Block, Expr, ExprKind, Ident, Lit, Pos, Program, Stmt, Suffix,
    };
    let app_option = m6_ast_field(ast, "অ্যাপ_ঘোষণা")?;
    for field in [
        "ইম্পোর্টগুলো",
        "স্ট্রাক্টগুলো",
        "এনামগুলো",
        "ফাংশনগুলো",
        "এক্সটার্নগুলো",
        "ধ্রুবকগুলো",
    ] {
        if !m6_ast_array(&m6_ast_field(ast, field)?)?.is_empty() {
            return Err(format!("M6 AST bridge does not support top-level '{}'", field));
        }
    }
    let app_values = m6_ast_variant(&app_option, "কিছু_বি", 1)?;
    let app = &app_values[0];
    m6_ast_variant(&m6_ast_field(app, "নাম")?, "খালি_বি", 0)?;
    let body = m6_ast_field(app, "বডি")?;
    let statements = m6_ast_array(&m6_ast_field(&body, "স্টেটগুলো")?)?;
    if statements.len() != 1 {
        return Err("M6 AST bridge supports one app expression statement".to_string());
    }

    let statement_values = m6_ast_variant(&statements[0], "এক্সপ্র_স্ট", 1)?;
    let expr = &statement_values[0];
    let expr_kind = m6_ast_field(expr, "ধরন")?;
    let postfix_values = m6_ast_variant(&expr_kind, "পোস্টফিক্স_এক", 2)?;
    let callee = &postfix_values[0];
    let callee_kind = m6_ast_field(callee, "ধরন")?;
    let ident_values = m6_ast_variant(&callee_kind, "আইডি_এক", 1)?;
    let ident_name = m6_ast_text(&m6_ast_field(&ident_values[0], "নাম")?)?;
    if ident_name != "লেখো" {
        return Err(format!(
            "M6 AST bridge supports লেখো calls, not '{}'",
            ident_name
        ));
    }

    let suffixes = m6_ast_array(&postfix_values[1])?;
    if suffixes.len() != 1 {
        return Err("M6 AST bridge supports one call suffix".to_string());
    }
    let call_values = m6_ast_variant(&suffixes[0], "কল_সাফ", 2)?;
    let args = m6_ast_array(&call_values[0])?;
    if args.len() != 1 {
        return Err("M6 AST bridge supports one লেখো argument".to_string());
    }
    let arg_kind = m6_ast_field(&args[0], "ধরন")?;
    let literal_values = m6_ast_variant(&arg_kind, "লিট_এক", 1)?;
    let string_values = m6_ast_variant(&literal_values[0], "স্ট্র_লি", 1)?;
    let text = m6_ast_text(&string_values[0])?;

    let pos = Pos { line: 1, col: 1 };
    let callee = Expr {
        kind: ExprKind::Ident(Ident {
            name: "লেখো".to_string(),
            pos,
        }),
        pos,
    };
    let text_arg = Expr {
        kind: ExprKind::Lit(Lit::Str(text.to_string())),
        pos,
    };
    let call = Expr {
        kind: ExprKind::Postfix(
            Box::new(callee),
            vec![Suffix::Call(vec![], vec![text_arg], pos)],
        ),
        pos,
    };
    Ok(Program {
        imports: vec![],
        structs: vec![],
        enums: vec![],
        funcs: vec![],
        externs: vec![],
        consts: vec![],
        app: Some(AppDecl {
            name: None,
            body: Block {
                stmts: vec![Stmt::Expr(call)],
            },
        }),
    })
}

fn m6_ast_owned(value: &kolom_interp::Value) -> Result<kolom_interp::Value, String> {
    let mut owned = value.clone();
    for _ in 0..64 {
        match owned {
            kolom_interp::Value::Shared(shared) => owned = shared.borrow().clone(),
            other => return Ok(other),
        }
    }
    Err("M6 AST contains too many shared wrappers".to_string())
}

fn m6_ast_field(value: &kolom_interp::Value, field: &str) -> Result<kolom_interp::Value, String> {
    match m6_ast_owned(value)? {
        kolom_interp::Value::Map(fields) => fields
            .borrow()
            .get(field)
            .cloned()
            .ok_or_else(|| format!("M6 AST value is missing field '{}'", field)),
        other => Err(format!(
            "M6 AST expected a record for field '{}', got {}",
            field,
            m6_ast_value_kind(&other)
        )),
    }
}

fn m6_ast_variant(
    value: &kolom_interp::Value,
    expected: &str,
    expected_arity: usize,
) -> Result<Vec<kolom_interp::Value>, String> {
    match m6_ast_owned(value)? {
        kolom_interp::Value::Enum(enumeration) => {
            let (variant, payload) = enumeration.borrow().clone();
            if variant != expected {
                return Err(format!(
                    "M6 AST expected variant '{}', got '{}'",
                    expected, variant
                ));
            }
            if payload.len() != expected_arity {
                return Err(format!(
                    "M6 AST variant '{}' expected {} payload values, got {}",
                    expected,
                    expected_arity,
                    payload.len()
                ));
            }
            Ok(payload)
        }
        other => Err(format!(
            "M6 AST expected enum variant '{}', got {}",
            expected,
            m6_ast_value_kind(&other)
        )),
    }
}

fn m6_ast_array(value: &kolom_interp::Value) -> Result<Vec<kolom_interp::Value>, String> {
    match m6_ast_owned(value)? {
        kolom_interp::Value::Arr(items) => Ok(items.borrow().clone()),
        other => Err(format!(
            "M6 AST expected an array, got {}",
            m6_ast_value_kind(&other)
        )),
    }
}

fn m6_ast_text(value: &kolom_interp::Value) -> Result<String, String> {
    match m6_ast_owned(value)? {
        kolom_interp::Value::Txt(text) => Ok(text),
        other => Err(format!(
            "M6 AST expected text, got {}",
            m6_ast_value_kind(&other)
        )),
    }
}

fn m6_ast_value_kind(value: &kolom_interp::Value) -> &'static str {
    match value {
        kolom_interp::Value::Num(_) => "number",
        kolom_interp::Value::Dec(_) => "decimal",
        kolom_interp::Value::Txt(_) => "text",
        kolom_interp::Value::Bool(_) => "boolean",
        kolom_interp::Value::Ch(_) => "character",
        kolom_interp::Value::Null => "null",
        kolom_interp::Value::Arr(_) => "array",
        kolom_interp::Value::Shared(_) => "shared value",
        kolom_interp::Value::Map(_) => "record",
        kolom_interp::Value::Tuple(_) => "tuple",
        kolom_interp::Value::Enum(_) => "enum",
        kolom_interp::Value::Func(_) => "function",
        kolom_interp::Value::BuiltinMethod(_, _) => "built-in method",
    }
}

fn compile_m6_program(prog: &kolom_syntax::ast::Program) -> Result<String, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_BUILD_ID: AtomicU64 = AtomicU64::new(0);

    let exe_name = prog
        .app
        .as_ref()
        .and_then(|app| app.name.as_ref())
        .map(|name| name.name.as_str())
        .unwrap_or("m6_output");

    let build_dir = std::env::temp_dir().join(format!(
        "kolom-m6-{}-{}",
        std::process::id(),
        NEXT_BUILD_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&build_dir)
        .map_err(|e| format!("M6 বিল্ড ফোল্ডার তৈরি করা যায়নি: {}", e))?;
    match build_program_for_target(
        &prog,
        exe_name,
        kolom_codegen_cranelift::Target::host(),
        &build_dir,
    ) {
        Ok(exe_path) => Ok(exe_path.to_string_lossy().into_owned()),
        Err(build_error) => match std::fs::remove_dir_all(&build_dir) {
            Ok(()) => Err(build_error),
            Err(cleanup_error) => Err(format!(
                "{}; M6 build cleanup failed: {}",
                build_error, cleanup_error
            )),
        },
    }
}

fn cmd_new(name: Option<&String>) -> ExitCode {
    let project_name = match name {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => {
            eprintln!("ব্যবহার: kolom নতুন <প্রকল্পের_নাম>");
            return ExitCode::FAILURE;
        }
    };
    let dir = std::path::Path::new(&project_name);
    if dir.exists() {
        eprintln!("ত্রুটি: '{}' আগেই আছে", project_name);
        return ExitCode::FAILURE;
    }
    if std::fs::create_dir_all(dir).is_err() {
        eprintln!("ত্রুটি: ফোল্ডার তৈরি করা যায়নি");
        return ExitCode::FAILURE;
    }

    let main_src = format!(
        "অ্যাপ {} {{\n\n    লেখো(\"হ্যালো, {}!\")\n\n}}\n",
        project_name, project_name
    );
    let main_path = dir.join("main.ক");
    if std::fs::write(&main_path, main_src.as_bytes()).is_err() {
        eprintln!("ত্রুটি: main.ক লেখা যায়নি");
        return ExitCode::FAILURE;
    }

    if let Err(e) = kolom_pkg::Manifest::new(&project_name).save(dir) {
        eprintln!("ত্রুটি: কলম.toml লেখা যায়নি: {}", e);
        return ExitCode::FAILURE;
    }

    println!("প্রকল্প '{}' তৈরি হয়েছে", project_name);
    println!("  {}/main.ক", project_name);
    println!("  {}/{}", project_name, kolom_pkg::MANIFEST_FILE);
    println!();
    println!("চালাতে:");
    println!("  kolom চালাও {}/main.ক", project_name);
    println!("বিল্ড করতে:");
    println!("  kolom বিল্ড {}/main.ক", project_name);
    ExitCode::SUCCESS
}

fn cmd_add(rest: &[String]) -> ExitCode {
    let mut reference: Option<String> = None;
    let mut positional: Vec<&String> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        if a == "--রেফ" || a == "--ref" {
            reference = rest.get(i + 1).cloned();
            i += 2;
            continue;
        }
        positional.push(a);
        i += 1;
    }
    let (name, url) = match (positional.first(), positional.get(1)) {
        (Some(n), Some(u)) => (n.to_string(), u.to_string()),
        _ => {
            eprintln!("ব্যবহার: kolom যোগ <নাম> <git-url> --রেফ <tag>");
            return ExitCode::FAILURE;
        }
    };
    let Some(reference) = reference else {
        eprintln!("ত্রুটি: --রেফ <tag> দিতে হবে (যেমন: --রেফ v1.0.0)");
        return ExitCode::FAILURE;
    };

    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mut manifest = kolom_pkg::Manifest::load(&cwd).unwrap_or_else(|_| {
        let project_name = cwd
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "প্রকল্প".to_string());
        kolom_pkg::Manifest::new(&project_name)
    });
    manifest.dependencies.insert(
        name.clone(),
        kolom_pkg::Dependency {
            git: url.clone(),
            reference: reference.clone(),
        },
    );
    if let Err(e) = manifest.save(&cwd) {
        eprintln!("ত্রুটি: {}", e);
        return ExitCode::FAILURE;
    }
    println!("'{}' যোগ হয়েছে ({} @ {})", name, url, reference);
    println!("ইনস্টল করতে: kolom ইনস্টল");
    ExitCode::SUCCESS
}

fn cmd_install() -> ExitCode {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    if kolom_pkg::Manifest::load(&cwd).is_err() {
        eprintln!("ত্রুটি: এই ফোল্ডারে কোনো {} নেই", kolom_pkg::MANIFEST_FILE);
        return ExitCode::FAILURE;
    }
    let existing_lock = kolom_pkg::Lockfile::load(&cwd).unwrap_or_default();
    match kolom_pkg::install(&cwd, &existing_lock) {
        Ok(lock) => {
            let count = lock.packages.len();
            if let Err(e) = lock.save(&cwd) {
                eprintln!("ত্রুটি: {}", e);
                return ExitCode::FAILURE;
            }
            println!("{}টি প্যাকেজ ইনস্টল হয়েছে", bn_num(count as u32));
            for p in &lock.packages {
                let short = &p.commit[..p.commit.len().min(12)];
                println!("  {} ({})", p.name, short);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ত্রুটি: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn cmd_remove(name: Option<&String>) -> ExitCode {
    let name = match name {
        Some(n) => n,
        None => {
            eprintln!("ব্যবহার: kolom মুছো <নাম>");
            return ExitCode::FAILURE;
        }
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mut manifest = match kolom_pkg::Manifest::load(&cwd) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("ত্রুটি: {}", e);
            return ExitCode::FAILURE;
        }
    };
    if manifest.dependencies.remove(name).is_none() {
        eprintln!("ত্রুটি: '{}' নির্ভরতা তালিকায় নেই", name);
        return ExitCode::FAILURE;
    }
    if let Err(e) = manifest.save(&cwd) {
        eprintln!("ত্রুটি: {}", e);
        return ExitCode::FAILURE;
    }
    let pkg_dir = kolom_pkg::packages_dir(&cwd).join(name);
    if pkg_dir.exists() {
        let _ = std::fs::remove_dir_all(&pkg_dir);
    }
    println!("'{}' সরানো হয়েছে", name);
    println!("লক ফাইল হালনাগাদ করতে: kolom ইনস্টল");
    ExitCode::SUCCESS
}

fn cmd_edit(path: Option<&String>) -> ExitCode {
    let path = match path {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            eprintln!("ব্যবহার: kolom পাতা <ফাইল.ক>");
            return ExitCode::FAILURE;
        }
    };
    match editor::run(&path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ত্রুটি: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn cmd_target() -> ExitCode {
    println!("কলম টার্গেট");
    println!();
    println!("  windows   Windows x64 — Win32/GDI UI (ডিফল্ট)");
    println!("             কোনো বাইরের টুল লাগে না।");
    println!("  linux     Linux x64 — স্ট্যাটিক musl বাইনারি, কনসোল মোড");
    println!("             কোনো বাইরের টুল লাগে না।");
    println!("  android   aarch64 (arm64-v8a) — স্ট্যাটিক বিল্ড, কনসোল মোড");
    println!("             বিল্ড-মেশিনে Android NDK লাগে (Bionic কোনো Rust");
    println!("             টুলচেইনের সাথে বান্ডলড আসে না, musl-এর মতো নয়) —");
    println!("             ANDROID_NDK_HOME (বা ANDROID_HOME/ANDROID_SDK_ROOT)");
    println!("             দিয়ে পথ দিতে হবে।");
    println!();
    println!("ব্যবহার: kolom বিল্ড <ফাইল> <টার্গেট>");
    println!("উদাহরণ:");
    println!("  kolom বিল্ড main.ক windows");
    println!("  kolom বিল্ড main.ক linux");
    println!("  ANDROID_NDK_HOME=<NDK-এর পথ> kolom বিল্ড main.ক android");
    ExitCode::SUCCESS
}

/// Escapes a payload for the `--stable` dump. Deliberately minimal and
/// fully specified: a backslash, the three whitespace characters that
/// would break the line/field structure, and C0/DEL become escapes —
/// everything else, Bengali included, stays literal UTF-8.
///
/// This exists because Rust's `{:?}` is not a specification. It escapes by
/// `char::is_printable`, which treats Bengali combining marks as
/// unprintable, so `অ্যাপ` dumps as `"অ\u{9cd}য\u{9be}প"` — every one of
/// the golden fixtures hits this. Matching that byte-for-byte from a
/// self-hosted lexer would mean carrying Rust's Unicode printability table
/// in Kolom forever, and would test formatting rather than lexing.
fn stable_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            '\t' => out.push_str(r"\t"),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!(r"\u{{{:x}}}", c as u32))
            }
            c => out.push(c),
        }
    }
    out
}

/// One tab-separated record per token: line, column, kind tag, payload.
/// Positions are plain ASCII decimal here — `bn_num` is for humans reading
/// the default dump, not for a machine diffing this one.
fn stable_token_line(t: &kolom_lexer::Token) -> String {
    use kolom_lexer::{NumTok, TokenKind};
    let (kind, payload) = match &t.kind {
        TokenKind::Ident(s) => ("IDENT", stable_escape(s)),
        TokenKind::Kw(k) => ("KW", stable_escape(k)),
        TokenKind::Num(NumTok::Int(n)) => ("INT", n.to_string()),
        TokenKind::Num(NumTok::Float(f)) => ("FLOAT", f.to_string()),
        TokenKind::Str(s) => ("STR", stable_escape(s)),
        TokenKind::Chr(c) => ("CHR", stable_escape(&c.to_string())),
        TokenKind::Newline => ("NL", String::new()),
        TokenKind::Op(o) => ("OP", stable_escape(o)),
    };
    format!("{}\t{}\t{}\t{}", t.line, t.col, kind, payload)
}

fn cmd_lex(path: Option<&String>, stable: bool) -> ExitCode {
    let (src, _file) = match read_source(path) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let (tokens, errs) = lex(&src);
    if stable {
        for t in &tokens {
            println!("{}", stable_token_line(t));
        }
        for e in &errs {
            println!("ERR\t{}\t{}\t{}", e.line, e.col, stable_escape(&e.message));
        }
        return if errs.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    for t in &tokens {
        println!("{:>4}:{:<4} {:?}", t.line, bn_num(t.col), t.kind);
    }
    for e in &errs {
        println!("{:>4}:{:<4} ত্রুটি: {}", e.line, bn_num(e.col), e.message);
    }
    if errs.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Dumps the parsed AST via `{:#?}` (every AST node already derives
/// `Debug`) — deterministic, complete, and diffable, which is exactly what
/// a self-hosted parser needs to be checked against byte-for-byte. See
/// `docs/v2-prerequisites.md` §৭ and `scripts/diff-dump.ps1`.
fn cmd_ast(path: Option<&String>, stable: bool) -> ExitCode {
    let (src, file) = match read_source(path) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let (tokens, lex_errs) = lex(&src);
    if !lex_errs.is_empty() {
        if stable {
            print!("{}", stable_ast::dump_errors("lex", &lex_errs));
        } else {
            print_diags("ত্রুটি", &file, &lex_errs);
        }
        return ExitCode::FAILURE;
    }
    let (prog, parse_errs) = kolom_syntax::parse(tokens);
    if !parse_errs.is_empty() {
        if stable {
            print!("{}", stable_ast::dump_errors("parse", &parse_errs));
        } else {
            print_diags("ত্রুটি", &file, &parse_errs);
        }
        return ExitCode::FAILURE;
    }
    if stable {
        print!("{}", stable_ast::dump(&prog));
    } else {
        println!("{:#?}", prog);
    }
    ExitCode::SUCCESS
}

/// Runs the type-checker (`kolom_sema::analyze`) and, in `--stable` mode, prints
/// one `ERR<TAB>sema<TAB>line<TAB>col<TAB>message` record per diagnostic —
/// matching the format `kolom ast --stable` uses for lex/parse errors, so the
/// self-hosted analyzer in `selfhost/compiler/সিমা.ক` can be diffed against it.
fn cmd_sema(path: Option<&String>, stable: bool) -> ExitCode {
    let (src, file) = match read_source(path) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let (tokens, lex_errs) = lex(&src);
    if !lex_errs.is_empty() {
        if stable {
            print!("{}", stable_ast::dump_errors("lex", &lex_errs));
        } else {
            print_diags("ত্রুটি", &file, &lex_errs);
        }
        return ExitCode::FAILURE;
    }
    let (mut prog, parse_errs) = kolom_syntax::parse(tokens);
    if !parse_errs.is_empty() {
        if stable {
            print!("{}", stable_ast::dump_errors("parse", &parse_errs));
        } else {
            print_diags("ত্রুটি", &file, &parse_errs);
        }
        return ExitCode::FAILURE;
    }
    let name = display_file_name(&file);
    let main_dir = std::path::Path::new(&file)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    if let Err(e) = resolve_user_modules(&mut prog, &main_dir) {
        eprintln!("ত্রুটি: {}", e);
        return ExitCode::FAILURE;
    }
    let sema_errs = kolom_sema::analyze(&prog);
    if !sema_errs.is_empty() {
        if stable {
            print!("{}", stable_ast::dump_errors("sema", &sema_errs));
        } else {
            print_diags("ত্রুটি", &name, &sema_errs);
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod m6_ast_bridge_tests {
    use super::*;

    #[test]
    fn invalid_program_value_returns_a_clear_error() {
        let error = decode_m6_ast(&kolom_interp::Value::Null).unwrap_err();
        assert_eq!(
            error,
            "M6 AST expected a record for field 'অ্যাপ_ঘোষণা', got null"
        );
    }
}
