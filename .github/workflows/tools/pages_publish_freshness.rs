use std::{env, fs::OpenOptions, io::Write, process::Command};

const MASTER_REF: &str = "refs/heads/master";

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
    let output = Command::new("git")
        .args(["ls-remote", "--exit-code"])
        .arg(remote)
        .arg(MASTER_REF)
        .env("GIT_TERMINAL_PROMPT", "0")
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
