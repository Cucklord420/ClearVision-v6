const BUILD_WORKFLOW: &str = include_str!("../build.yml");

fn workflow_job(name: &str) -> &'static str {
    let marker = if BUILD_WORKFLOW.contains("\r\n") {
        format!("\r\n  {name}:\r\n")
    } else {
        format!("\n  {name}:\n")
    };
    let after_job = BUILD_WORKFLOW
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
