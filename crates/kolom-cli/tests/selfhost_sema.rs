use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repository root")
}

fn kolom_exe() -> PathBuf {
    let mut path = std::env::current_exe().expect("test executable path");
    path.pop();
    path.pop();
    path.join(format!("kolom{}", std::env::consts::EXE_SUFFIX))
}

fn run_sema(path: &Path) -> String {
    let repo = repo_root();
    let output = Command::new(kolom_exe())
        .arg("চালাও")
        .arg(repo.join("selfhost").join("compiler").join("main_সিমা.ক"))
        .arg(path)
        .current_dir(&repo)
        .output()
        .expect("run self-hosted sema driver");
    assert!(
        output.status.success(),
        "sema driver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn fixture(name: &str) -> PathBuf {
    repo_root()
        .join("crates")
        .join("kolom-cli")
        .join("tests")
        .join("golden")
        .join(name)
        .join("main.ক")
}

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "kolom-m5-sema-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create isolated M5 fixture directory");
        Self(path)
    }

    fn source(&self, source: &str) -> PathBuf {
        let path = self.0.join("main.ক");
        fs::write(&path, source).expect("write isolated M5 fixture");
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove isolated M5 fixture directory");
    }
}

#[test]
fn selfhost_sema_accepts_stdlib_user_module_and_extern_fixtures() {
    for name in [
        "21_stdlib_math",
        "28_user_module",
        "54_extern_ffi",
    ] {
        let output = run_sema(&fixture(name));
        assert!(
            output.contains("OK\t"),
            "{name}: expected successful self-hosted semantic analysis:\n{output}"
        );
        assert!(
            !output.contains("ERR\t"),
            "{name}: unexpected diagnostic:\n{output}"
        );
    }
}

#[test]
fn selfhost_sema_resolves_module_names_and_checks_extern_calls() {
    let dir = TestDir::new();
    fs::write(
        dir.0.join("helper.ক"),
        "ইম্পোর্ট dep\nফাংশন দ্বিগুণ(সংখ্যা x) -> সংখ্যা {\n    রিটার্ন যোগ(x, x)\n}\n",
    )
    .expect("write helper module");
    fs::write(
        dir.0.join("dep.ক"),
        "ফাংশন যোগ(সংখ্যা a, সংখ্যা b) -> সংখ্যা {\n    রিটার্ন a + b\n}\n",
    )
    .expect("write transitive dependency");

    let output = run_sema(&dir.source(
        "ইম্পোর্ট helper\nঅ্যাপ {\n    দ্বিগুণ(২১)\n}\n",
    ));
    assert!(
        output.contains("OK\t"),
        "transitive sibling modules should merge before semantic analysis:\n{output}"
    );

    let output = run_sema(&dir.source(
        "ইম্পোর্ট helper\nঅ্যাপ {\n    helper.দ্বিগুণ(২১)\n}\n",
    ));
    assert!(
        output.contains("আপনার নিজের মডিউল"),
        "qualified sibling-module access should be rejected:\n{output}"
    );

    let output = run_sema(&dir.source(
        "ইম্পোর্ট helper\nফাংশন দ্বিগুণ(সংখ্যা x) -> সংখ্যা {\n    রিটার্ন x\n}\nঅ্যাপ {}\n",
    ));
    assert!(
        output.contains("দুটি ফাংশনের একই নাম"),
        "sibling declarations should not silently overwrite local functions:\n{output}"
    );

    let output = run_sema(&dir.source(
        "অ্যাপ {\n    গণিত.বর্গমূল(৪.০)\n}\n",
    ));
    assert!(
        output.contains("ইম্পোর্ট করা হয়নি"),
        "stdlib access without an import should be rejected:\n{output}"
    );

    let output = run_sema(&dir.source(
        "ইম্পোর্ট গণিত\nঅ্যাপ {\n    গণিত.অজানা_ফাংশন()\n}\n",
    ));
    assert!(
        output.contains("মডিউল 'গণিত'-এ 'অজানা_ফাংশন' নেই"),
        "unknown stdlib members should be rejected:\n{output}"
    );

    let output = run_sema(&dir.source(
        "ইম্পোর্ট গণিত\nঅ্যাপ {\n    গণিত.বর্গমূল(৪)\n}\n",
    ));
    assert!(
        output.contains("ফাংশন আর্গুমেন্টের টাইপ মেলে না"),
        "known math signatures should check argument types:\n{output}"
    );

    let output = run_sema(&dir.source(
        "এক্সটার্ন \"C\" {\n    ফাংশন native_value(সংখ্যা x) -> সংখ্যা\n}\nঅ্যাপ {\n    native_value(\"ভুল\")\n}\n",
    ));
    assert!(
        output.contains("ফাংশন আর্গুমেন্টের টাইপ মেলে না"),
        "extern arguments should use ordinary function type checking:\n{output}"
    );

    let output = run_sema(&dir.source(
        "এক্সটার্ন \"C\" {\n    ফাংশন native_value(সংখ্যা x) -> সংখ্যা\n}\nঅ্যাপ {\n    native_value()\n}\n",
    ));
    assert!(
        output.contains("ফাংশন আর্গুমেন্টের সংখ্যা মেলে না"),
        "extern arity should be checked:\n{output}"
    );
}
