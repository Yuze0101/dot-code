use dot_code::peering::{
    PeerSession, append_field, now_ms, peers_root, read_field, search_field, send_message,
    wait_field,
};
use std::fs;
use std::thread;
use std::time::Duration;
use tempfile::tempdir;

fn setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let temp = tempdir().unwrap();
    let home = temp.path().join("home");
    let workspace = temp.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&workspace).unwrap();
    (temp, home, workspace)
}

fn open_session(
    home: &std::path::Path,
    workspace: &std::path::Path,
    root: &std::path::Path,
    id: &str,
) -> PeerSession {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    PeerSession::open(home, workspace, &dir, id).unwrap()
}

#[test]
fn shared_field_entries_are_incremental_and_searchable() {
    let (_temp, home, workspace) = setup();
    let root = peers_root(&home, &workspace);
    fs::create_dir_all(&root).unwrap();

    assert!(append_field(&root, "s1", "one", "   ").is_err());

    let first = append_field(&root, "s1", "one", "claim: parser.rs is mine").unwrap();
    let second = append_field(&root, "s2", "two", "found: tests pass").unwrap();
    assert!(first.id < second.id);

    let all = read_field(&root, None, 0, None);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, first.id);
    assert_eq!(all[1].id, second.id);

    let incremental = read_field(&root, Some(first.id.as_str()), 0, None);
    assert_eq!(incremental.len(), 1);
    assert_eq!(incremental[0].id, second.id);

    let notes = read_field(&root, None, 0, Some("note"));
    assert_eq!(notes.len(), 2);

    let found = search_field(&root, None, "PARSER", 10);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, first.id);

    let found_since = search_field(&root, Some(first.id.as_str()), "parser", 10);
    assert!(found_since.is_empty());
}

#[test]
fn wait_field_times_out_and_wakes_on_new_entry() {
    let (_temp, home, workspace) = setup();
    let root = peers_root(&home, &workspace);
    fs::create_dir_all(&root).unwrap();
    let seed = append_field(&root, "s1", "one", "seed").unwrap();

    // Waiting at the current tail with no new entries times out empty.
    assert!(wait_field(&root, None, 120).is_empty());

    let root_writer = root.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(180));
        append_field(&root_writer, "s2", "two", "later entry").unwrap();
    });
    let started = now_ms();
    let arrived = wait_field(&root, Some(seed.id.as_str()), 5000);
    assert_eq!(arrived.len(), 1);
    assert!(arrived[0].id > seed.id);
    assert!(now_ms().saturating_sub(started) < 4000);
    let text = arrived[0]
        .data
        .get("text")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    assert!(text.contains("later entry"));
}

#[test]
fn capture_digest_surfaces_shared_field_entries_with_cursor() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let a = open_session(&home, &workspace, &dirs, "session-aaaa");
    let mut b = open_session(&home, &workspace, &dirs, "session-bbbb");

    let initial = b.capture();
    b.ack_capture(&initial);

    append_field(
        a.root(),
        "session-aaaa",
        "parser",
        "claim: parser.rs is mine",
    )
    .unwrap();
    let capture = b.capture();
    assert!(capture.digest.contains("<field>"));
    assert!(capture.digest.contains("</field>"));
    assert!(capture.digest.contains("cursor: "));
    assert!(capture.digest.contains("claim: parser.rs is mine"));
    assert!(!capture.digest.contains("</peers>"));
    b.ack_capture(&capture);

    // Acknowledged entries are not repeated in the next tail snapshot.
    let next = b.capture();
    assert!(!next.digest.contains("claim: parser.rs is mine"));
    b.ack_capture(&next);
}

#[test]
fn new_peer_initial_capture_includes_recent_field_history() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let a = open_session(&home, &workspace, &dirs, "session-aaaa");
    append_field(
        a.root(),
        "session-aaaa",
        "one",
        "claim: existing shared context",
    )
    .unwrap();
    let mut b = open_session(&home, &workspace, &dirs, "session-bbbb");
    let capture = b.capture();
    assert!(
        capture.digest.contains("claim: existing shared context"),
        "{}",
        capture.digest
    );
    b.ack_capture(&capture);
    let next = b.capture();
    assert!(!next.digest.contains("claim: existing shared context"));
}

#[test]
fn long_peer_messages_keep_full_text_and_oversized_stay_unread() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let _a = open_session(&home, &workspace, &dirs, "session-aaaa");
    let mut b = open_session(&home, &workspace, &dirs, "session-bbbb");
    let first = b.capture();
    b.ack_capture(&first);

    let long = format!("{}TAIL-MARKER", "x".repeat(320));
    send_message(&home, &workspace, "session-aaaa", "session-bbbb", &long).unwrap();
    let capture = b.capture();
    assert!(capture.digest.contains("TAIL-MARKER"), "{}", capture.digest);
    assert!(
        !capture
            .digest
            .contains("[truncated; run: peer inbox --all]")
    );
    assert_eq!(capture.message_ids.len(), 1);
    b.ack_capture(&capture);

    // Larger than the fixed digest budget: show a truncated view but never ack it.
    let huge = format!("{}HUGE-TAIL", "y".repeat(4000));
    send_message(&home, &workspace, "session-aaaa", "session-bbbb", &huge).unwrap();
    let capture = b.capture();
    assert!(
        capture.message_ids.is_empty(),
        "oversized message must stay unread"
    );
    assert!(
        capture.digest.contains("truncated; run: peer inbox --all"),
        "{}",
        capture.digest
    );
    b.ack_capture(&capture);
    let again = b.capture();
    assert!(again.message_ids.is_empty());
    assert!(again.digest.contains("truncated; run: peer inbox --all"));
}
