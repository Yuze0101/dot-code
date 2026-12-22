use crate::changes;
use crate::host::Host;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChecks {
    pub state: String,
    pub passed: u32,
    pub total: u32,
    pub failed_name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewInfo {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub head_branch: String,
    pub base_branch: String,
    pub additions: u32,
    pub deletions: u32,
    pub mergeable: String,
    pub merge_state_status: Option<String>,
    pub checks: ReviewChecks,
    pub url: Option<String>,
    pub state: String,
    pub draft: bool,
    pub review_decision: Option<String>,
    pub reviewers: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub no_pr_reason: Option<String>,
    pub repository: Option<String>,
    pub pr: Option<ReviewInfo>,
}

impl Host {
    pub fn review_status(&self, cwd: &Path) -> ReviewStatus {
        let Some(root) = changes::repository_root(cwd) else {
            return ReviewStatus {
                reason: Some("Current directory is not a Git repository.".to_string()),
                ..ReviewStatus::default()
            };
        };
        let remote_url = crate::git::git_output(&root, &["remote", "get-url", "origin"])
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|value| !value.is_empty());
        let repository = remote_url.as_deref().and_then(github_repository);
        let has_remote = remote_url.is_some()
            || crate::git::git_output(&root, &["remote"])
                .is_some_and(|output| !String::from_utf8_lossy(&output.stdout).trim().is_empty());
        if !has_remote {
            return ReviewStatus {
                reason: Some("No git remote is configured; PR status is unavailable.".to_string()),
                repository,
                ..ReviewStatus::default()
            };
        }
        let output = Command::new("gh")
            .args([
                "pr",
                "view",
                "--json",
                "number,title,author,headRefName,baseRefName,additions,deletions,mergeable,mergeStateStatus,statusCheckRollup,url,state,isDraft,reviewDecision,reviewRequests",
            ])
            .current_dir(&root)
            .env("GH_PROMPT_DISABLED", "1")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output();
        let output = match output {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return ReviewStatus {
                    reason: Some(
                        "GitHub CLI (gh) is not installed; PR status is unavailable.".to_string(),
                    ),
                    repository,
                    ..ReviewStatus::default()
                };
            }
            Err(error) => {
                return ReviewStatus {
                    reason: Some(format!("Could not run GitHub CLI (gh): {error}")),
                    repository,
                    ..ReviewStatus::default()
                };
            }
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if is_no_pr_message(&stderr) || is_no_pr_message(&stdout) {
                return ReviewStatus {
                    available: true,
                    no_pr_reason: Some(
                        "No pull request is associated with the current branch.".to_string(),
                    ),
                    repository,
                    ..ReviewStatus::default()
                };
            }
            let reason = [stderr.as_str(), stdout.as_str()]
                .into_iter()
                .flat_map(str::lines)
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("gh pr view failed")
                .to_string();
            return ReviewStatus {
                reason: Some(format!("PR status is unavailable: {reason}")),
                repository,
                ..ReviewStatus::default()
            };
        }
        match parse_gh_pr(&output.stdout) {
            Ok(pr) => ReviewStatus {
                available: true,
                reason: None,
                no_pr_reason: None,
                repository,
                pr: Some(pr),
            },
            Err(error) => ReviewStatus {
                reason: Some(format!("PR status is unavailable: {error}")),
                repository,
                ..ReviewStatus::default()
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhPr {
    number: u64,
    title: String,
    #[serde(default)]
    author: Option<GhAuthor>,
    head_ref_name: String,
    base_ref_name: String,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    #[serde(default)]
    mergeable: Option<String>,
    #[serde(default)]
    merge_state_status: Option<String>,
    #[serde(default)]
    status_check_rollup: Vec<GhCheck>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    review_decision: Option<String>,
    #[serde(default)]
    review_requests: Vec<GhReviewRequest>,
}

#[derive(Deserialize)]
struct GhAuthor {
    #[serde(default)]
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhCheck {
    #[serde(rename = "__typename")]
    typename: Option<String>,
    name: Option<String>,
    context: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    state: Option<String>,
}

#[derive(Deserialize)]
struct GhReviewRequest {
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

pub(crate) fn parse_gh_pr(bytes: &[u8]) -> Result<ReviewInfo, String> {
    let raw: GhPr = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let mergeable = match raw.mergeable.as_deref() {
        Some("MERGEABLE") => "mergeable",
        Some("CONFLICTING") => "conflict",
        _ if raw.merge_state_status.as_deref() == Some("DIRTY") => "conflict",
        _ => "unknown",
    };
    let mut passed = 0;
    let mut failed = 0;
    let mut running = 0;
    let mut failed_name = None;
    for check in &raw.status_check_rollup {
        let name = check
            .name
            .as_deref()
            .or(check.context.as_deref())
            .unwrap_or("check");
        let state = check_status(check);
        match state {
            "passed" => passed += 1,
            "failed" => {
                failed += 1;
                if failed_name.is_none() {
                    failed_name = Some(name.to_string());
                }
            }
            _ => running += 1,
        }
    }
    let total = passed + failed + running;
    let checks = ReviewChecks {
        state: if failed > 0 {
            "failed"
        } else if running > 0 {
            "running"
        } else if total > 0 {
            "passed"
        } else {
            "none"
        }
        .to_string(),
        passed,
        total,
        failed_name,
    };
    let reviewers = raw
        .review_requests
        .iter()
        .filter_map(|request| {
            request
                .login
                .clone()
                .or_else(|| request.slug.clone())
                .or_else(|| request.name.clone())
        })
        .filter(|name| !name.trim().is_empty())
        .collect();
    Ok(ReviewInfo {
        number: raw.number,
        title: raw.title,
        author: raw
            .author
            .map(|author| author.login)
            .filter(|login| !login.is_empty())
            .unwrap_or_else(|| "unknown".to_string()),
        head_branch: raw.head_ref_name,
        base_branch: raw.base_ref_name,
        additions: raw.additions,
        deletions: raw.deletions,
        mergeable: mergeable.to_string(),
        merge_state_status: raw.merge_state_status,
        checks,
        url: raw.url.filter(|url| !url.trim().is_empty()),
        state: raw.state.unwrap_or_else(|| "OPEN".to_string()),
        draft: raw.is_draft,
        review_decision: raw.review_decision.filter(|value| !value.is_empty()),
        reviewers,
    })
}

fn check_status(check: &GhCheck) -> &'static str {
    if check.typename.as_deref() == Some("StatusContext") {
        return match check.state.as_deref() {
            Some("SUCCESS") => "passed",
            Some("FAILURE" | "ERROR") => "failed",
            _ => "running",
        };
    }
    if let Some(conclusion) = check
        .conclusion
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        return match conclusion {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => "passed",
            "FAILURE" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
            | "STALE" => "failed",
            _ => "running",
        };
    }
    if check.status.as_deref() == Some("COMPLETED") {
        "passed"
    } else {
        "running"
    }
}

fn is_no_pr_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("no pull requests found") || lower.contains("no pull request found")
}

fn github_repository(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if owner.is_empty() || name.is_empty() {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_response_maps_checks_branches_and_conflicts() {
        let raw = br#"{
            "number": 128,
            "title": "Fix boundary",
            "author": {"login": "alice"},
            "headRefName": "feat/boundary",
            "baseRefName": "main",
            "additions": 66,
            "deletions": 12,
            "mergeable": "CONFLICTING",
            "mergeStateStatus": "DIRTY",
            "statusCheckRollup": [
                {"__typename": "CheckRun", "name": "cargo test", "status": "COMPLETED", "conclusion": "FAILURE"},
                {"__typename": "CheckRun", "name": "clippy", "status": "COMPLETED", "conclusion": "SUCCESS"},
                {"__typename": "StatusContext", "context": "build", "state": "PENDING"}
            ],
            "url": "https://github.com/org/repo/pull/128",
            "state": "OPEN",
            "isDraft": false,
            "reviewDecision": "CHANGES_REQUESTED",
            "reviewRequests": [{"login": "bob"}]
        }"#;
        let review = parse_gh_pr(raw).unwrap();
        assert_eq!(review.number, 128);
        assert_eq!(review.author, "alice");
        assert_eq!(review.mergeable, "conflict");
        assert_eq!(review.checks.state, "failed");
        assert_eq!(review.checks.passed, 1);
        assert_eq!(review.checks.total, 3);
        assert_eq!(review.checks.failed_name.as_deref(), Some("cargo test"));
        assert_eq!(review.reviewers, vec!["bob"]);
    }

    #[test]
    fn github_remote_urls_map_to_repository_names() {
        assert_eq!(
            github_repository("git@github.com:Yuze0101/dot-code.git").as_deref(),
            Some("Yuze0101/dot-code")
        );
        assert_eq!(
            github_repository("https://github.com/Yuze0101/dot-code").as_deref(),
            Some("Yuze0101/dot-code")
        );
        assert_eq!(github_repository("https://example.com/a/b"), None);
    }
}
