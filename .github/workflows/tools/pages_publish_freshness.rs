use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const MASTER_REF: &str = "refs/heads/master";
static GIT_ISOLATION_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct GitIsolation {
    directory: PathBuf,
    global_config: PathBuf,
    temp_root: PathBuf,
}

impl GitIsolation {
    fn create() -> io::Result<Self> {
        let temp_root = env::temp_dir().canonicalize()?;
        for _attempt in 0..32 {
            let serial = GIT_ISOLATION_COUNTER.fetch_add(1, Ordering::Relaxed);
            let directory = temp_root.join(format!(
                "clearvision-pages-freshness-{}-{serial}",
                std::process::id()
            ));
            let builder = &mut fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }

            match builder.create(&directory) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }

            let directory = match directory.canonicalize() {
                Ok(directory) => directory,
                Err(error) => {
                    let _ = fs::remove_dir_all(&directory);
                    return Err(error);
                }
            };
            if directory.parent() != Some(temp_root.as_path()) {
                let _ = fs::remove_dir_all(&directory);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "temporary Git directory escaped the system temp directory",
                ));
            }

            let isolation = Self {
                global_config: directory.join("global.gitconfig"),
                directory,
                temp_root: temp_root.clone(),
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&isolation.directory, fs::Permissions::from_mode(0o700))?;
            }
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&isolation.global_config)?;
            return Ok(isolation);
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate an isolated Git directory",
        ))
    }

    fn configure(&self, command: &mut Command) {
        let path = env::var_os("PATH");
        command.env_clear();
        if let Some(path) = path {
            command.env("PATH", path);
        }
        command
            .env("GIT_CONFIG_COUNT", "0")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", &self.global_config)
            .env("GIT_TERMINAL_PROMPT", "0")
            .current_dir(&self.directory);
        #[cfg(windows)]
        {
            // Git for Windows rejects canonicalized verbatim paths in this setting.
            // Use Git's documented no-global-config value and keep DNS functional.
            command.env("GIT_CONFIG_GLOBAL", "/dev/null");
            if let Some(root) = env::var_os("SystemRoot") {
                command.env("SystemRoot", root);
            }
        }
    }
}

impl Drop for GitIsolation {
    fn drop(&mut self) {
        if let Ok(directory) = self.directory.canonicalize() {
            if directory.parent() == Some(self.temp_root.as_path()) {
                let _ = fs::remove_dir_all(directory);
            }
        }
    }
}

fn valid_sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn valid_repository(value: &str) -> bool {
    let mut segments = value.split('/');
    let Some(owner) = segments.next() else {
        return false;
    };
    let Some(repository) = segments.next() else {
        return false;
    };

    segments.next().is_none() && valid_segment(owner) && valid_segment(repository)
}

fn parse_master_sha(output: &str) -> Result<String, &'static str> {
    let mut lines = output.lines();
    let line = lines.next().ok_or("master ref was not returned")?;
    if lines.next().is_some() {
        return Err("master lookup returned multiple refs");
    }

    let (sha, reference) = line
        .split_once('\t')
        .ok_or("master lookup returned malformed output")?;
    if reference != MASTER_REF || !valid_sha(sha) {
        return Err("master lookup returned an invalid ref or revision");
    }

    Ok(sha.to_owned())
}

fn is_current_sha(expected: &str, current: &str) -> bool {
    valid_sha(expected) && valid_sha(current) && expected == current
}

fn run() -> Result<(), &'static str> {
    let expected_sha = env::var("GITHUB_SHA").map_err(|_| "GITHUB_SHA is missing")?;
    if !valid_sha(&expected_sha) {
        return Err("GITHUB_SHA is invalid; refusing to publish");
    }

    let repository = env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is missing")?;
    if !valid_repository(&repository) {
        return Err("GITHUB_REPOSITORY is invalid; refusing to publish");
    }

    let remote = format!("https://github.com/{repository}.git");
    let isolation = GitIsolation::create().map_err(|_| "could not isolate Git configuration")?;
    let mut command = Command::new("git");
    command
        .args(["ls-remote", "--exit-code"])
        .arg(remote)
        .arg(MASTER_REF);
    isolation.configure(&mut command);
    let output = command
        .output()
        .map_err(|_| "could not start the master ref lookup")?;
    if !output.status.success() {
        return Err("could not verify current master; refusing to publish");
    }

    let stdout =
        String::from_utf8(output.stdout).map_err(|_| "master ref lookup returned invalid text")?;
    let current_sha = parse_master_sha(&stdout)?;
    let is_current = is_current_sha(&expected_sha, &current_sha);

    if !is_current {
        eprintln!("Skipping stale Pages publish for {expected_sha}; master is at {current_sha}.");
    }

    let output_path = env::var_os("GITHUB_OUTPUT").ok_or("GITHUB_OUTPUT is missing")?;
    let mut workflow_output = OpenOptions::new()
        .append(true)
        .open(output_path)
        .map_err(|_| "could not write the workflow freshness result")?;
    writeln!(workflow_output, "current={is_current}")
        .map_err(|_| "could not write the workflow freshness result")?;

    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Pages freshness guard failed: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_git_starts_without_inheriting_user_configuration() {
        let isolation = GitIsolation::create().expect("create isolated Git fixture");
        let url = "https://fixture.invalid/project.git";
        let mut command = Command::new("git");
        command
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "url.https://other.invalid/.insteadOf")
            .env("GIT_CONFIG_VALUE_0", "https://fixture.invalid/");
        isolation.configure(&mut command);
        // --get-url exercises ls-remote's configuration without contacting a host.
        let result = command
            .args(["ls-remote", "--get-url", url])
            .output()
            .expect("start Git for Windows");
        assert!(result.status.success(), "Git rejected its configuration");
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), url);
        let root = env::var_os("SystemRoot").expect("Windows system directory");
        assert!(command.get_envs().any(|(key, value)| {
            key.eq_ignore_ascii_case("SystemRoot") && value == Some(root.as_os_str())
        }));
    }

    #[cfg(unix)]
    fn synthetic_git_command(isolation: &GitIsolation) -> Command {
        let mut command = Command::new("git");
        isolation.configure(&mut command);
        command
    }

    #[cfg(unix)]
    fn assert_synthetic_master(output: std::process::Output, expected_sha: &str) {
        assert!(
            output.status.success(),
            "synthetic local lookup must succeed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).expect("Git ref output is UTF-8"),
            format!("{expected_sha}\t{MASTER_REF}\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn inherited_or_repository_git_configuration_cannot_forge_master() {
        let isolation = GitIsolation::create().expect("create isolated Git fixture");
        let source = isolation.directory.join("source");
        let remote = isolation.directory.join("remote.git");
        let mut init = synthetic_git_command(&isolation);
        init.args(["init", "--quiet", "--initial-branch=master"])
            .arg(&source);
        assert!(init
            .output()
            .expect("initialize synthetic source")
            .status
            .success());

        fs::write(source.join("synthetic.txt"), b"synthetic fixture")
            .expect("write synthetic source file");
        let mut add = synthetic_git_command(&isolation);
        add.arg("-C")
            .arg(&source)
            .args(["add", "--", "synthetic.txt"]);
        assert!(add
            .output()
            .expect("stage synthetic source")
            .status
            .success());

        let mut commit = synthetic_git_command(&isolation);
        commit.arg("-C").arg(&source).args([
            "-c",
            "user.name=Synthetic Probe",
            "-c",
            "user.email=probe@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "synthetic fixture",
        ]);
        assert!(commit
            .output()
            .expect("commit synthetic source")
            .status
            .success());

        let mut rev_parse = synthetic_git_command(&isolation);
        rev_parse.arg("-C").arg(&source).args(["rev-parse", "HEAD"]);
        let fake_sha = String::from_utf8(rev_parse.output().expect("read synthetic commit").stdout)
            .expect("commit SHA is UTF-8")
            .trim()
            .to_owned();
        assert!(valid_sha(&fake_sha));

        let mut clone = synthetic_git_command(&isolation);
        clone
            .arg("clone")
            .arg("--quiet")
            .arg("--bare")
            .arg(&source)
            .arg(&remote);
        assert!(clone
            .output()
            .expect("create synthetic bare remote")
            .status
            .success());

        let file_url = format!("file://{}", remote.display());
        let untrusted_url = "https://127.0.0.1:0/freshness.git";
        let rewrite_key = format!("url.{file_url}.insteadOf");

        let mut inherited_config = Command::new("git");
        inherited_config
            .args(["ls-remote", "--exit-code", untrusted_url, MASTER_REF])
            .current_dir(&isolation.directory)
            .env_clear()
            .env(
                "PATH",
                env::var_os("PATH").expect("PATH is available for Git"),
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", &isolation.global_config)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", &rewrite_key)
            .env("GIT_CONFIG_VALUE_0", untrusted_url);
        assert_synthetic_master(
            inherited_config
                .output()
                .expect("run inherited-config control"),
            &fake_sha,
        );

        let poisoned_checkout = isolation.directory.join("checkout");
        let mut checkout_init = synthetic_git_command(&isolation);
        checkout_init
            .args(["init", "--quiet"])
            .arg(&poisoned_checkout);
        assert!(checkout_init
            .output()
            .expect("initialize poisoned checkout")
            .status
            .success());
        let local_config_path = poisoned_checkout.join(".git").join("config");
        let mut local_config = OpenOptions::new()
            .append(true)
            .open(local_config_path)
            .expect("open synthetic local Git config");
        writeln!(
            local_config,
            "\n[url \"{file_url}\"]\n\tinsteadOf = {untrusted_url}"
        )
        .expect("write synthetic URL rewrite");

        let mut local_config_control = Command::new("git");
        local_config_control
            .args(["ls-remote", "--exit-code", untrusted_url, MASTER_REF])
            .current_dir(&poisoned_checkout)
            .env_clear()
            .env(
                "PATH",
                env::var_os("PATH").expect("PATH is available for Git"),
            )
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", &isolation.global_config);
        assert_synthetic_master(
            local_config_control
                .output()
                .expect("run local-config control"),
            &fake_sha,
        );

        let mut protected_lookup = Command::new("git");
        protected_lookup
            .args(["ls-remote", "--exit-code", untrusted_url, MASTER_REF])
            .current_dir(&poisoned_checkout)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", &rewrite_key)
            .env("GIT_CONFIG_VALUE_0", untrusted_url);
        isolation.configure(&mut protected_lookup);
        let protected_output = protected_lookup
            .output()
            .expect("start isolated loopback lookup");
        assert!(
            !protected_output.status.success(),
            "isolated lookup must reject both synthetic rewrite sources"
        );
    }

    const SHA1: &str = "0123456789abcdef0123456789abcdef01234567";
    const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn accepts_a_single_master_ref() {
        let output = format!("{SHA1}\t{MASTER_REF}\n");
        assert_eq!(parse_master_sha(&output), Ok(SHA1.to_owned()));
    }

    #[test]
    fn rejects_missing_wrong_or_ambiguous_master_refs() {
        assert!(parse_master_sha("").is_err());
        assert!(parse_master_sha(&format!("{SHA1}\trefs/heads/release\n")).is_err());
        assert!(parse_master_sha(&format!(
            "{SHA1}\t{MASTER_REF}\n{SHA256}\trefs/heads/feature\n"
        ))
        .is_err());
        assert!(parse_master_sha("not-a-git-ref").is_err());
    }

    #[test]
    fn accepts_sha1_and_sha256_object_ids_only() {
        assert!(valid_sha(SHA1));
        assert!(valid_sha(SHA256));
        assert!(!valid_sha("0123456789abcdef"));
        assert!(!valid_sha("g123456789abcdef0123456789abcdef01234567"));
    }

    #[test]
    fn validates_repository_segments_before_building_the_remote_url() {
        assert!(valid_repository("Cucklord420/ClearVision-v6"));
        assert!(!valid_repository(""));
        assert!(!valid_repository("owner"));
        assert!(!valid_repository("owner/repo/extra"));
        assert!(!valid_repository("owner/../repo"));
        assert!(!valid_repository("owner/repo;command"));
    }

    #[test]
    fn permits_only_the_expected_master_revision_to_publish() {
        assert!(is_current_sha(SHA1, SHA1));
        assert!(!is_current_sha(SHA1, SHA256));
        assert!(!is_current_sha("invalid", SHA1));
    }
}
