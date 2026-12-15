use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

#[test]
fn selfhost_ast_matches_stable_on_compiler_sources() {
    let repo = repo_root();
    let dir = repo.join("selfhost").join("compiler");
    let self_driver = dir.join("main_এস্ট.ক");
    for entry in fs::read_dir(&dir).expect("read selfhost compiler dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("ক") {
            continue;
        }
        let ref_out = Command::new(kolom_exe())
            .arg("ast")
            .arg("--stable")
            .arg(&path)
            .current_dir(&repo)
            .output()
            .expect("run stable ast");
        let self_out = Command::new(kolom_exe())
            .arg("চালাও")
            .arg(&self_driver)
            .arg(&path)
            .current_dir(&repo)
            .output()
            .expect("run selfhost ast driver");
        assert!(
            ref_out.status.success(),
            "{}: stable ast failed:\n{}",
            path.display(),
            String::from_utf8_lossy(&ref_out.stderr)
        );
        assert!(
            self_out.status.success(),
            "{}: selfhost ast failed:\n{}",
            path.display(),
            String::from_utf8_lossy(&self_out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&ref_out.stdout),
            String::from_utf8_lossy(&self_out.stdout),
            "{}: AST mismatch",
            path.display()
        );
    }
}
