const BUILD_WORKFLOW: &str = include_str!("../build.yml");
const TEST_WORKFLOW: &str = include_str!("../test.yml");
const FRESHNESS_SOURCE: &str = include_str!("../tools/pages_publish_freshness.rs");
const GITLAB_WORKFLOW: &str = include_str!("../../../.gitlab-ci.yml");

fn gitlab_job(workflow: &str, name: &str) -> String {
    let workflow = workflow.replace("\r\n", "\n");
    let marker = format!("\n{name}:\n");
    let job = workflow
        .split_once(&marker)
        .expect("GitLab must define the requested job")
        .1;
    let end = job
        .split_inclusive('\n')
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some((start, line))
        })
        .find(|(_, line)| !line.starts_with(' ') && !line.trim().is_empty())
        .map_or(job.len(), |(offset, _)| offset);
    job[..end].to_owned()
}

#[test]
fn gitlab_job_checks_preserve_rules_across_checkout_line_endings() {
    let lf = GITLAB_WORKFLOW.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    for name in ["verify", "pages"] {
        assert_eq!(gitlab_job(&lf, name), gitlab_job(&crlf, name));
    }
}

#[test]
fn gitlab_pages_requires_the_default_branch_for_every_pipeline_source() {
    let pages = gitlab_job(GITLAB_WORKFLOW, "pages");
    let rules = pages
        .split_once("  rules:\n")
        .expect("Pages must use an explicit default-branch rule")
        .1;

    assert_eq!(
        rules.trim(),
        "- if: '$CI_COMMIT_BRANCH && $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH'"
    );
    assert!(!pages.contains("  only:"));
    assert!(!pages.contains("  except:"));
}

#[test]
fn gitlab_review_pipelines_validate_styles_without_publishing() {
    let verify = gitlab_job(GITLAB_WORKFLOW, "verify");
    let pages = gitlab_job(GITLAB_WORKFLOW, "pages");

    assert!(verify.contains("  stage: test\n"));
    assert!(verify.contains("  script: &verify_commands\n    - npm test\n    - npm run build\n"));
    assert!(pages.contains("  script: *verify_commands\n"));
    assert!(!verify.contains("  artifacts:"));
    assert!(verify.contains(concat!(
        "  rules:\n",
        "    - if: '$CI_PIPELINE_SOURCE == \"merge_request_event\"'\n",
        "    - if: '$CI_COMMIT_BRANCH && $CI_OPEN_MERGE_REQUESTS && $CI_PIPELINE_SOURCE == \"push\"'\n",
        "      when: never\n",
        "    - if: '$CI_COMMIT_BRANCH && $CI_COMMIT_BRANCH != $CI_DEFAULT_BRANCH'\n"
    )));
}

fn workflow_job_in(workflow: &'static str, name: &str) -> &'static str {
    let marker = if workflow.contains("\r\n") {
        format!("\r\n  {name}:\r\n")
    } else {
        format!("\n  {name}:\n")
    };
    let after_job = workflow
        .split_once(marker.as_str())
        .expect("build workflow must define the requested job")
        .1;

    let mut offset = 0;
    for line in after_job.split_inclusive('\n') {
        if line.starts_with("  ") && !line.starts_with("    ") && line.trim_end().ends_with(':') {
            return &after_job[..offset];
        }
        offset += line.len();
    }

    after_job
}

fn workflow_job(name: &str) -> &'static str {
    workflow_job_in(BUILD_WORKFLOW, name)
}

fn job_field<'a>(job: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("    {name}:");
    job.lines()
        .find_map(|line| line.strip_prefix(&prefix).map(str::trim))
}

fn deploy_condition() -> &'static str {
    job_field(workflow_job("deploy"), "if").expect("deploy job must have an explicit condition")
}

fn condition_allows_publish(
    condition: &str,
    event_name: &str,
    ref_name: &str,
    build_result: &str,
    test_result: &str,
) -> bool {
    condition.split("&&").all(|term| match term.trim() {
        "github.event_name == 'push'" => event_name == "push",
        "github.ref == 'refs/heads/master'" => ref_name == "refs/heads/master",
        "success()" => build_result == "success",
        "needs.build.result == 'success'" => build_result == "success",
        "needs.build.outputs.styles_test_result == 'success'" => test_result == "success",
        _ => false,
    })
}

#[test]
fn styles_are_tested_before_build_and_artifact_upload() {
    let build = workflow_job("build");
    let test = build
        .find("run: npm test")
        .expect("build job must run npm test");
    let compile = build
        .find("run: npm run build")
        .expect("build job must compile production styles");
    let upload = build
        .find("uses: actions/upload-artifact@")
        .expect("build job must upload its compiled artifact");

    assert!(test < compile && compile < upload);
}

#[test]
fn deploy_downloads_the_artifact_created_by_the_build_job() {
    let build = workflow_job("build");
    let deploy = workflow_job("deploy");

    assert_eq!(job_field(deploy, "needs"), Some("build"));
    assert!(build.contains("name: clearvision-site"));
    assert!(deploy.contains("uses: actions/download-artifact@"));
    assert!(deploy.contains("name: clearvision-site"));
}

#[test]
fn deploy_gate_uses_the_actual_npm_test_step_outcome() {
    let build = workflow_job("build");
    let condition_terms: Vec<_> = deploy_condition().split("&&").map(str::trim).collect();

    assert!(build.contains("id: styles_test"));
    assert!(build.contains("styles_test_result: ${{ steps.styles_test.outcome }}"));
    assert!(condition_terms.contains(&"needs.build.outputs.styles_test_result == 'success'"));
}

#[test]
fn deploy_condition_names_the_successful_build_gate() {
    let terms: Vec<_> = deploy_condition().split("&&").map(str::trim).collect();

    assert!(terms.contains(&"success()"));
    assert!(terms.contains(&"needs.build.result == 'success'"));
}

#[test]
fn failed_test_blocks_pages_publish() {
    assert!(!condition_allows_publish(
        deploy_condition(),
        "push",
        "refs/heads/master",
        "failure",
        "failure"
    ));
}

#[test]
fn skipped_test_blocks_publish_even_if_build_steps_succeed() {
    assert!(!condition_allows_publish(
        deploy_condition(),
        "push",
        "refs/heads/master",
        "success",
        "skipped"
    ));
}

#[test]
fn cancelled_test_blocks_pages_publish() {
    assert!(!condition_allows_publish(
        deploy_condition(),
        "push",
        "refs/heads/master",
        "cancelled",
        "cancelled"
    ));
}

#[test]
fn only_successful_master_push_with_passed_test_can_publish() {
    let condition = deploy_condition();

    assert!(condition_allows_publish(
        condition,
        "push",
        "refs/heads/master",
        "success",
        "success"
    ));
    assert!(!condition_allows_publish(
        condition,
        "pull_request",
        "refs/heads/master",
        "success",
        "success"
    ));
    assert!(!condition_allows_publish(
        condition,
        "push",
        "refs/heads/feature",
        "success",
        "success"
    ));
}

#[test]
fn build_runs_the_stale_output_regression_after_install_and_before_style_tests() {
    let build = workflow_job("build");
    let install = build
        .find("run: npm ci --omit=optional")
        .expect("build job must install locked npm dependencies");
    let cleanup = build
        .find(".github/workflows/tests/clean_script.rs")
        .expect("build job must run the Rust cleanup regression");
    let styles = build
        .find("run: npm test")
        .expect("build job must compile test styles");

    assert!(install < cleanup && cleanup < styles);
}

#[test]
fn style_tests_run_the_stale_output_regression_on_ubuntu_and_macos() {
    let test = workflow_job_in(TEST_WORKFLOW, "test");

    assert!(test.contains("runs-on: ${{ matrix.os }}"));
    assert!(test.contains("os: [ubuntu-latest, macos-latest]"));
    let install = test
        .find("run: npm ci --omit=optional")
        .expect("style tests must install locked npm dependencies");
    let cleanup = test
        .find(".github/workflows/tests/clean_script.rs")
        .expect("style tests must run the Rust cleanup regression");
    let styles = test
        .find("run: npm test")
        .expect("style tests must compile test styles");

    assert!(install < cleanup && cleanup < styles);
    assert!(test.contains("name: compiled-test-styles-${{ matrix.os }}"));
}

#[test]
fn pages_publish_queue_serializes_runs_without_cancelling_active_deploys() {
    let deploy = workflow_job("deploy");

    assert!(deploy.contains("group: clearvision-pages-${{ github.repository }}"));
    assert!(deploy.lines().any(|line| line.trim() == "queue: max"));
    assert!(deploy
        .lines()
        .any(|line| line.trim() == "cancel-in-progress: false"));
    assert_eq!(job_field(deploy, "timeout-minutes"), Some("10"));
}

#[test]
fn publish_requires_freshness_check_after_checkout_and_artifact_download() {
    let deploy = workflow_job("deploy");
    let checkout = deploy
        .find("name: Checkout revision for freshness check")
        .expect("deploy must checkout the triggering revision");
    let download = deploy
        .find("name: Download compiled site")
        .expect("deploy must download the verified build artifact");
    let freshness = deploy
        .find(".github/workflows/tools/pages_publish_freshness.rs")
        .expect("deploy must run the Rust freshness guard");
    let publish = deploy
        .find("uses: peaceiris/actions-gh-pages@")
        .expect("deploy must retain the pinned Pages publisher");

    assert!(checkout < download && download < freshness && freshness < publish);
    assert!(deploy.contains("if: steps.freshness.outputs.current == 'true'"));
}

#[test]
fn both_workflows_run_the_rust_freshness_guard_regressions() {
    let command = "rustc --edition=2021 --test .github/workflows/tools/pages_publish_freshness.rs";

    assert!(BUILD_WORKFLOW.contains(command));
    assert!(TEST_WORKFLOW.contains(command));
}

#[test]
fn freshness_guard_uses_a_direct_git_lookup_and_workflow_output() {
    assert!(FRESHNESS_SOURCE.contains("Command::new(\"git\")"));
    assert!(FRESHNESS_SOURCE.contains("refs/heads/master"));
    assert!(FRESHNESS_SOURCE.contains("GIT_TERMINAL_PROMPT"));
    assert!(FRESHNESS_SOURCE.contains("current="));
}
