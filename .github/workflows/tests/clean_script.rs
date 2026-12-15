use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static FIXTURE_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TestFixture(PathBuf);

impl TestFixture {
    fn create() -> Self {
        loop {
            let serial = FIXTURE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "clearvision-clean-regression-{}-{serial}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => panic!("cannot create isolated cleanup regression fixture"),
            }
        }
    }
}

impl Drop for TestFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn npm_clean_removes_stale_public_and_test_outputs() {
    let project_root = env::current_dir().expect("test must run from the repository root");
    let fixture = TestFixture::create();

    fs::copy(
        project_root.join("package.json"),
        fixture.0.join("package.json"),
    )
    .expect("copy package scripts into the isolated fixture");

    for (directory, stale_file) in [
        ("public", "stale-public-output.css"),
        ("test", "stale-test-output.css"),
    ] {
        let output_directory = fixture.0.join(directory);
        fs::create_dir(&output_directory).expect("create stale output directory");
        fs::write(output_directory.join(stale_file), b"stale output")
            .expect("create stale output marker");
    }

    let dependency_bin = env::var_os("CLEARVISION_TEST_NPM_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| project_root.join("node_modules").join(".bin"));
    let mut search_paths = vec![dependency_bin];
    if let Some(existing_path) = env::var_os("PATH") {
        search_paths.extend(env::split_paths(&existing_path));
    }
    let path = env::join_paths(search_paths).expect("build npm script search path");

    #[cfg(windows)]
    let npm = "npm.cmd";
    #[cfg(not(windows))]
    let npm = "npm";

    let output = Command::new(npm)
        .arg("--prefix")
        .arg(&fixture.0)
        .args(["run", "clean"])
        .current_dir(&project_root)
        .env("PATH", path)
        .output()
        .expect("npm must be installed to run the cleanup regression");

    assert!(
        output.status.success(),
        "npm run clean must succeed for an isolated fixture"
    );
    assert!(
        !fixture.0.join("public").exists(),
        "npm run clean must remove stale public output"
    );
    assert!(
        !fixture.0.join("test").exists(),
        "npm run clean must remove stale test output"
    );
}
