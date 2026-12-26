use dot_code::peering::{
    ChangeRecord, PathChange, PeerSession, diff_snapshots, read_inbox, send_message,
    snapshot_workspace, workspace_hash,
};
use std::fs;
use tempfile::tempdir;

fn record(path: &str, diff: &str) -> ChangeRecord {
    ChangeRecord {
        generation: 0,
        timestamp_ms: 0,
        paths: vec![PathChange {
            path: path.to_string(),
            status: "modified".to_string(),
            hash: None,
        }],
        summary: format!("modified {path}"),
        diff: diff.to_string(),
        tool: "bash".to_string(),
        description: "edit".to_string(),
    }
}

#[test]
fn peer_edits_reject_stale_write_and_deliver_once() {
    let temp = tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("work");
    let dir_a = temp.path().join("session-a");
    let dir_b = temp.path().join("session-b");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(workspace.join("shared.txt"), "base\n").unwrap();
    fs::write(workspace.join("other.txt"), "other\n").unwrap();

    let mut a = PeerSession::open(&home, &workspace, &dir_a, "session-a").unwrap();
    let mut b = PeerSession::open(&home, &workspace, &dir_b, "session-b").unwrap();

    // B observes the workspace before A edits.
    let capture_b = b.capture();
    let mut watermark_b = capture_b.watermark.clone();

    // A publishes a verified edit.
    let capture_a = a.capture();
    let mut watermark_a = capture_a.watermark;
    a.check_edit(&watermark_a, &["shared.txt".to_string()])
        .unwrap();
    fs::write(workspace.join("shared.txt"), "changed by a\n").unwrap();
    let warning = a.publish_change(
        &mut watermark_a,
        record(
            "shared.txt",
            "--- a/shared.txt\n+++ b/shared.txt\n-base\n+changed by a\n",
        ),
    );
    assert!(warning.is_none());

    // B's declared write is stale: peer changed the path since observation.
    let conflict = b
        .check_edit(&watermark_b, &["shared.txt".to_string()])
        .expect_err("stale peer write must be rejected");
    assert!(conflict.peer_paths.contains(&"shared.txt".to_string()));
    assert!(conflict.message.contains("[conflict]"));
    assert!(conflict.message.contains("changed by a"));
    assert!(
        b.check_edit(&watermark_b, &["other.txt".to_string()])
            .is_ok()
    );

    // A fresh capture observes A's generation and accepts the write again.
    let capture_b2 = b.capture();
    watermark_b = capture_b2.watermark;
    b.check_edit(&watermark_b, &["shared.txt".to_string()])
        .unwrap();

    // External edits after the capture are also rejected.
    fs::write(workspace.join("other.txt"), "external\n").unwrap();
    let conflict = b
        .check_edit(&watermark_b, &["other.txt".to_string()])
        .expect_err("external change must be rejected");
    assert!(conflict.external_paths.contains(&"other.txt".to_string()));
    assert!(conflict.message.contains("Changed on disk"));

    // Invalid paths are rejected without touching the filesystem.
    let conflict = b
        .check_edit(&watermark_b, &["../escape".to_string()])
        .expect_err("parent traversal must be rejected");
    assert_eq!(conflict.invalid_paths, vec!["../escape".to_string()]);

    // Sequential local edits remain valid after the watermark is refreshed.
    fs::write(workspace.join("other.txt"), "local edit\n").unwrap();
    let mut watermark_b = b.capture().watermark;
    b.check_edit(&watermark_b, &["other.txt".to_string()])
        .unwrap();
    b.publish_change(
        &mut watermark_b,
        record(
            "other.txt",
            "--- a/other.txt\n+++ b/other.txt\n-external\n+local edit\n",
        ),
    );
    b.check_edit(&watermark_b, &["other.txt".to_string()])
        .unwrap();

    // Plans and status are broadcast and messages are delivered once.
    a.write_plan("Refactor the parser").unwrap();
    a.set_status("running").unwrap();
    a.send_message("session-b", "please keep off shared.txt")
        .unwrap();
    let capture = b.capture();
    assert!(capture.digest.contains("Refactor the parser"));
    assert!(capture.digest.contains("running"));
    assert!(capture.digest.contains("please keep off shared.txt"));
    assert_eq!(capture.message_ids.len(), 1);
    b.ack_capture(&capture);
    let next = b.capture();
    assert!(!next.digest.contains("please keep off shared.txt"));
    assert_eq!(read_inbox(&home, &workspace, "session-b").len(), 1);
}

#[test]
fn simultaneous_publish_reports_after_the_fact_overlap() {
    let temp = tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("work");
    let dir_a = temp.path().join("session-a");
    let dir_b = temp.path().join("session-b");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(workspace.join("x.txt"), "base\n").unwrap();

    let mut a = PeerSession::open(&home, &workspace, &dir_a, "session-a").unwrap();
    let mut b = PeerSession::open(&home, &workspace, &dir_b, "session-b").unwrap();
    let mut wm_a = a.capture().watermark;
    let mut wm_b = b.capture().watermark;

    fs::write(workspace.join("x.txt"), "from a\n").unwrap();
    a.publish_change(&mut wm_a, record("x.txt", ""));
    fs::write(workspace.join("x.txt"), "from b\n").unwrap();
    let warning = b.publish_change(&mut wm_b, record("x.txt", ""));
    assert!(warning.is_some(), "after-the-fact overlap must be reported");
    assert!(warning.unwrap().contains("also changed"));
}

#[test]
fn snapshots_diff_added_modified_deleted() {
    let temp = tempdir().unwrap();
    let workspace = temp.path();
    fs::write(workspace.join("keep.txt"), "same").unwrap();
    fs::write(workspace.join("gone.txt"), "old").unwrap();
    fs::write(workspace.join("change.txt"), "v1").unwrap();
    let before = snapshot_workspace(workspace).unwrap();
    fs::write(workspace.join("change.txt"), "v2-longer").unwrap();
    fs::remove_file(workspace.join("gone.txt")).unwrap();
    fs::write(workspace.join("new.txt"), "new").unwrap();
    let after = snapshot_workspace(workspace).unwrap();
    let changes = diff_snapshots(&before, &after);
    let status = |path: &str| {
        changes
            .iter()
            .find(|change| change.path == path)
            .map(|change| change.status.as_str())
    };
    assert_eq!(status("new.txt"), Some("added"));
    assert_eq!(status("gone.txt"), Some("deleted"));
    assert_eq!(status("change.txt"), Some("modified"));
    assert_eq!(status("keep.txt"), None);
}

#[test]
fn free_function_send_message_round_trips() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let workspace = temp.path().join("w");
    fs::create_dir_all(&workspace).unwrap();
    send_message(home, &workspace, "cli-1", "session-b", "hello").unwrap();
    let inbox = read_inbox(home, &workspace, "session-b");
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].from, "cli-1");
    assert_eq!(inbox[0].text, "hello");
    assert_eq!(workspace_hash(&workspace).len(), 32);
}
