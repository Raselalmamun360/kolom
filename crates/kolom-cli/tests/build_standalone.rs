//! Milestone-5: end-to-end check that `কলম বিল্ড` produces a working native
//! executable with **no C compiler reachable at all**.
//!
//! This is the acceptance test for the whole migration: it runs the real
//! `kolom` binary with a PATH scrubbed of every gcc/clang/cc/cl, so if the
//! build path had any lingering dependency on an external C compiler, it
//! would fail here rather than silently succeeding on a dev machine that
//! happens to have MinGW installed.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Path to the `kolom` binary built alongside this test.
fn kolom_exe() -> PathBuf {
    // .../target/<profile>/deps/build_standalone-<hash>.exe
    let mut dir = std::env::current_exe().unwrap();
    dir.pop();
    dir.pop();
    dir.join(format!("kolom{}", std::env::consts::EXE_SUFFIX))
}

/// A PATH with every directory containing a C compiler removed.
fn path_without_c_compilers() -> String {
    let names = ["gcc", "clang", "cc", "cl"];
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|dir| {
            !names.iter().any(|n| {
                dir.join(format!("{n}{}", std::env::consts::EXE_SUFFIX))
                    .exists()
            })
        })
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(if cfg!(windows) { ";" } else { ":" })
}

/// Assembles a kolom sysroot (runtime + linker + MinGW CRT/import libs) by
/// copying already-built artifacts, so this test exercises the actual
/// shipping configuration rather than a dev checkout's fallbacks.
///
/// This matters because those fallbacks locate MinGW's *libraries* by
/// finding `gcc.exe` on PATH — and this test deliberately removes gcc.
/// Those .a/.o files are data, not a compiler, but a packaged install must
/// carry its own copies rather than assume a compiler is present.
///
/// Deliberately does NOT shell out to cargo: this runs *inside* a cargo
/// test, and a nested `cargo build` blocks on the same target-directory
/// lock. Everything needed must already be built — see the skip message.
fn sysroot() -> Result<PathBuf, String> {
    use std::sync::OnceLock;
    static DIR: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    DIR.get_or_init(build_sysroot).clone()
}

fn build_sysroot() -> Result<PathBuf, String> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };

    let runtime = repo
        .join("target")
        .join("x86_64-pc-windows-gnu")
        .join(profile)
        .join("libkolom_runtime.a");
    if !runtime.exists() {
        return Err(format!(
            "GNU-target runtime not built. Run:\n    \
             cargo build{} -p kolom-runtime --target x86_64-pc-windows-gnu",
            if profile == "release" {
                " --release"
            } else {
                ""
            }
        ));
    }
    let lld = kolom_codegen_cranelift::link::find_linker().ok_or("rust-lld.exe not found")?;
    let mingw = find_mingw_root().ok_or("MinGW-w64 not found (set MINGW64_ROOT)")?;

    let out = std::env::temp_dir().join("kolom-standalone-sysroot");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("bin")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(out.join("lib")).map_err(|e| e.to_string())?;
    std::fs::copy(&runtime, out.join("libkolom_runtime.a")).map_err(|e| e.to_string())?;
    std::fs::copy(&lld, out.join("bin").join("rust-lld.exe")).map_err(|e| e.to_string())?;

    let ml = mingw.join("x86_64-w64-mingw32").join("lib");
    for f in [
        "crt2.o",
        "crtbegin.o",
        "crtend.o",
        "libmingw32.a",
        "libmingwex.a",
        "libmoldname.a",
        "libucrt.a",
        "libucrtbase.a",
        "libmsvcrt.a",
        "libkernel32.a",
        "libuser32.a",
        "libgdi32.a",
        "libadvapi32.a",
        "libshell32.a",
        "libuserenv.a",
        "libws2_32.a",
        "libbcrypt.a",
        "libntdll.a",
        "libsynchronization.a",
        "libole32.a",
        "liboleaut32.a",
    ] {
        let src = ml.join(f);
        if src.exists() {
            let _ = std::fs::copy(&src, out.join("lib").join(f));
        }
    }
    // libgcc lives under a version-stamped directory.
    if let Ok(entries) = std::fs::read_dir(mingw.join("lib").join("gcc").join("x86_64-w64-mingw32"))
    {
        for e in entries.flatten() {
            for f in ["libgcc.a", "libgcc_eh.a"] {
                let src = e.path().join(f);
                if src.exists() {
                    let _ = std::fs::copy(&src, out.join("lib").join(f));
                }
            }
        }
    }
    Ok(out)
}

fn find_mingw_root() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MINGW64_ROOT") {
        let p = PathBuf::from(p);
        if p.join("x86_64-w64-mingw32").join("lib").is_dir() {
            return Some(p);
        }
    }
    // A MinGW on PATH: <root>/bin/gcc.exe. Read PATH before it is scrubbed.
    for d in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        if d.join("gcc.exe").exists() {
            if let Some(root) = d.parent() {
                if root.join("x86_64-w64-mingw32").join("lib").is_dir() {
                    return Some(root.to_path_buf());
                }
            }
        }
    }
    None
}

fn fixture_dir(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join(rel)
}

/// Builds `fixture` with a C-compiler-free PATH and asserts its output
/// matches the same `expected.txt` the interpreter is checked against,
/// rather than a hand-written string — a hardcoded expectation here once
/// masked a real digit-formatting divergence from the interpreter.
fn assert_fixture_matches_reference(fixture: &str) {
    let dir = fixture_dir(fixture);
    let expected = std::fs::read_to_string(dir.join("expected.txt"))
        .unwrap_or_else(|e| panic!("{fixture}: cannot read expected.txt: {e}"));
    let got = build_and_run(&dir.join("main.ক"));
    let norm = |s: &str| s.replace("\r\n", "\n");
    assert_eq!(
        norm(&got),
        norm(&expected),
        "{fixture}: output differs from the reference expected.txt"
    );
}

/// Builds `src_path` via the real CLI (with a C-compiler-free PATH) and
/// returns the produced executable's stdout.
fn build_and_run(src_path: &Path) -> String {
    let kolom = kolom_exe();
    assert!(
        kolom.exists(),
        "kolom binary not found at {}",
        kolom.display()
    );
    let sysroot = sysroot().unwrap_or_else(|e| panic!("cannot assemble sysroot: {e}"));

    let out = Command::new(&kolom)
        .arg("বিল্ড")
        .arg(src_path)
        .env("PATH", path_without_c_compilers())
        .env("KOLOM_SYSROOT", &sysroot)
        .output()
        .expect("failed to run kolom");
    assert!(
        out.status.success(),
        "কলম বিল্ড failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // The CLI prints the path of the executable it produced.
    let exe = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(!exe.is_empty(), "kolom printed no output path");
    assert!(
        Path::new(&exe).exists(),
        "reported exe does not exist: {exe}"
    );

    let run = Command::new(&exe)
        .output()
        .expect("failed to run produced exe");
    assert!(
        run.status.success(),
        "produced exe exited {:?}:\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8_lossy(&run.stdout).into_owned()
}

#[test]
fn build_hello_without_any_c_compiler() {
    assert_fixture_matches_reference("01_hello");
}

#[test]
fn build_functions_without_any_c_compiler() {
    assert_fixture_matches_reference("03_functions");
}

#[test]
fn build_first_class_functions_without_any_c_compiler() {
    assert_fixture_matches_reference("52_first_class_fn");
}

#[test]
fn build_arrays_without_any_c_compiler() {
    assert_fixture_matches_reference("07_arrays");
}

/// Regression test for a real memory-corruption bug in `যোগ_করো`'s first
/// implementation (found during a pre-v2.0 "how would a self-hosted lexer's
/// growing token list perform" audit, docs/v2-prerequisites.md §৬): native
/// `যোগ_করো` called `kl_arr_push`, which is fixed-capacity by contract
/// (`কলom-runtime`'s own module doc: "caller guarantees len < cap" — used
/// elsewhere only to fill an array literal already allocated at its exact
/// final size) — pushing past an array's starting capacity of 0 wrote past
/// the allocation, corrupting heap metadata. A handful of pushes survived
/// by luck (small overwrites rarely disturb allocator bookkeeping); 10,000
/// string pushes reliably crashed with STATUS_HEAP_CORRUPTION. Fixed with a
/// new `kl_arr_push_grow` runtime entry point (real amortized doubling,
/// returns the possibly-relocated pointer for codegen to write back — see
/// `lower_push` in kolom-codegen-cranelift). This test pushes 200,000
/// heap-backed (`লেখা`) elements — large enough that the old bug reliably
/// crashed and small enough to run in well under a second now.
#[test]
fn build_array_push_grows_correctly_at_scale() {
    let dir = std::env::temp_dir().join("kolom-array-push-test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("main.ক");
    std::fs::write(
        &path,
        "অ্যাপ {\n\
            ধরি v: লেখা[] = []\n\
            ধরি i = ০\n\
            যতক্ষণ (i < 200000) {\n                যোগ_করো(v, \"টোকেন\")\n                i = i + ১\n            }\n\
            লেখো(লেখায়(দৈর্ঘ্য(v)))\n            লেখো(v[০])\n            লেখো(v[199999])\n        }\n",
    )
    .unwrap();
    let got = build_and_run(&path);
    let norm = |s: &str| s.replace("\r\n", "\n");
    assert_eq!(
        norm(&got),
        "200000\nটোকেন\nটোকেন\n",
        "যোগ_করো did not grow/refcount correctly at scale"
    );
}

/// `54_extern_ffi` calls a real kolom-runtime symbol (already statically
/// linked into every native Kolom binary) through a user-written `এক্সটার্ন
/// "C"` block — proving the declaration actually resolves and links, not
/// just parses/type-checks. Not `assert_fixture_matches_reference`: এক্সটার্ন
/// calls are native-only (the interpreter errors on purpose — see
/// `crates/kolom-cli/tests/golden/54_extern_ffi/expected.txt`), so this
/// fixture's two `expected.txt`-shaped answers genuinely differ by backend.
#[test]
fn build_extern_ffi_links_and_calls_real_symbol() {
    let got = build_and_run(&fixture_dir("54_extern_ffi").join("main.ক"));
    let norm = |s: &str| s.replace("\r\n", "\n");
    assert_eq!(
        norm(&got),
        "120\n5040\n",
        "kl_math_factorial via এক্সটার্ন did not link/call correctly"
    );
}

#[test]
fn selfhost_frontend_extern_bridge_builds_and_runs_native_binary() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let driver = repo
        .join("selfhost")
        .join("compiler")
        .join("test_m6_codegen.ক");
    let sysroot = sysroot().unwrap_or_else(|e| panic!("cannot assemble sysroot: {e}"));
    let run_driver = Command::new(kolom_exe())
        .arg("run")
        .arg(&driver)
        .env("PATH", path_without_c_compilers())
        .env("KOLOM_SYSROOT", &sysroot)
        .output()
        .expect("failed to run M6 self-hosting driver");
    assert!(
        run_driver.status.success(),
        "M6 driver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_driver.stdout),
        String::from_utf8_lossy(&run_driver.stderr)
    );

    let output = String::from_utf8_lossy(&run_driver.stdout);
    let mut lines = output.lines();
    assert_eq!(lines.next(), Some("M6_FRONTEND_OK"));
    let exe = PathBuf::from(lines.next().expect("M6 bridge printed no executable path"));
    assert!(lines.next().is_none(), "unexpected extra M6 driver output");
    assert!(
        exe.starts_with(std::env::temp_dir()),
        "M6 executable path escaped the system temp directory: {}",
        exe.display()
    );
    let expected_exe = format!("m6_output{}", std::env::consts::EXE_SUFFIX);
    assert_eq!(
        exe.file_name().and_then(|name| name.to_str()),
        Some(expected_exe.as_str())
    );
    let build_dir = exe.parent().expect("M6 executable has no build directory");
    let build_dir_name = build_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    assert!(
        build_dir_name.starts_with("kolom-m6-"),
        "M6 executable has an unexpected build directory: {}",
        build_dir.display()
    );
    let run_exe = Command::new(&exe)
        .output()
        .expect("failed to run M6-generated executable");
    assert!(
        run_exe.status.success(),
        "M6-generated executable failed:\n{}",
        String::from_utf8_lossy(&run_exe.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run_exe.stdout).replace("\r\n", "\n"),
        "Hello from compiled binary!\n"
    );

    std::fs::remove_file(&exe).expect("failed to remove M6-generated executable");
    std::fs::remove_dir(build_dir).expect("failed to remove empty M6 build directory");
}

fn assert_selfhost_ast_matches_rust(
    kolom: &Path,
    driver: &Path,
    source: &Path,
    label: &str,
) {
    let reference = Command::new(kolom)
        .args(["ast", "--stable"])
        .arg(source)
        .output()
        .expect("failed to run Rust stable AST dumper");
    assert!(
        reference.status.success(),
        "{label}: Rust stable AST failed:\n{}",
        String::from_utf8_lossy(&reference.stderr)
    );

    let selfhosted = Command::new(kolom)
        .arg("চালাও")
        .arg(driver)
        .arg(source)
        .output()
        .expect("failed to run self-hosted AST dumper");
    assert!(
        selfhosted.status.success(),
        "{label}: self-hosted AST failed:\n{}",
        String::from_utf8_lossy(&selfhosted.stderr)
    );

    assert_eq!(
        String::from_utf8_lossy(&selfhosted.stdout),
        String::from_utf8_lossy(&reference.stdout),
        "{label}: self-hosted stable AST differs from Rust"
    );
}

#[test]
fn selfhost_ast_matches_rust_on_m4_regressions() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let driver = repo
        .join("selfhost")
        .join("compiler")
        .join("main_এস্ট.ক");
    let kolom = kolom_exe();

    for fixture in [
        "03_functions",
        "19_ok_for_each",
        "48_compound_assign",
        "53_generics",
        "71_block_expr",
        "73_unit_literal",
    ] {
        assert_selfhost_ast_matches_rust(
            &kolom,
            &driver,
            &fixture_dir(fixture).join("main.ক"),
            fixture,
        );
    }

    assert_selfhost_ast_matches_rust(&kolom, &driver, &driver, "self-hosted compiler source");
}

/// Regression test for a native STATUS_STACK_OVERFLOW crash found during a
/// pre-v2.0 completeness pass (docs/v2-prerequisites.md §৬): a natively-
/// compiled recursive Kolom function overflowed PE's default stack reserve
/// (~1MB) at only ~15,000-25,000 frames deep, silently — no message at all,
/// unlike the interpreter's Rust-runtime-provided guard-page handler (fixed
/// separately, see `run_on_deep_stack` in `main.rs` and `deep_recursion.rs`).
/// This is the same failure class in the *other* backend, and arguably the
/// more important one for v2.0: a self-hosted compiler is exactly the kind
/// of recursive-descent-parsing, recursive-AST-walking program that would
/// hit it, and self-hosting's whole point is to eventually run natively,
/// not interpreted. Fixed in `kolom-codegen-cranelift/src/link.rs` with a
/// `--stack` reserve on the Windows link command — confirmed by hand up to
/// 1,000,000 frames before landing this as a permanent, smaller-depth test.
#[test]
fn build_deep_recursion_does_not_overflow_native_stack() {
    let dir = std::env::temp_dir().join("kolom-native-stack-test");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("main.ক");
    std::fs::write(
        &path,
        "ফাংশন গণনা(সংখ্যা n) -> সংখ্যা {\n\
            যদি (n <= ০) {\n                রিটার্ন ০\n            }\n\
            রিটার্ন ১ + গণনা(n - ১)\n\
        }\n\
        অ্যাপ {\n            লেখো(লেখায়(গণনা(100000)))\n        }\n",
    )
    .unwrap();
    let got = build_and_run(&path);
    assert_eq!(
        got.trim(),
        "100000",
        "natively-compiled recursion at depth 100000 crashed or gave the wrong answer"
    );
}

// `55_module_stress` (docs/v2-prerequisites.md §৮) deliberately mixes
// এনাম/মিলাও, জেনারিক্স, and first-class function values with এক্সটার্ন —
// and only এক্সটার্ন is native-codegen-ready today (see §১/§৩/§৪'s "নেটিভ
// কোডজেন বাকি" notes), so this fixture is interpreted-only for now; its
// native-build coverage is `54_extern_ffi` above, isolating the one piece
// that *is* codegen-ready. A native build of the full mixed fixture will
// become meaningful once the others land — see `emit()`'s graceful
// "অজানা struct 'T'"/similar errors for what's still missing.

/// Sanity check on the test's own premise: if a C compiler were still
/// reachable through the scrubbed PATH, the tests above would prove nothing.
#[test]
fn scrubbed_path_really_has_no_c_compiler() {
    let scrubbed = path_without_c_compilers();
    for name in ["gcc", "clang", "cc", "cl"] {
        let found = std::env::split_paths(&scrubbed).any(|d| {
            d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
                .exists()
        });
        assert!(!found, "{name} still reachable on the scrubbed PATH");
    }
}
