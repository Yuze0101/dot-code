use dot_code::peering::events::write_event_with_ns;
use dot_code::peering::{
    ChangeRecord, EVENT_TTL_MS, EventQuery, PathChange, PeerSession, cleanup_events, list_members,
    mark_messages_read, now_ms, peers_root, query_events, read_inbox, read_seen, resolve_member,
    send_message, set_label, summarize_event, update_plan,
};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::tempdir;

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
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
fn event_field_is_immutable_sorted_bucketed_and_ttl_cleaned() {
    let (temp, home, workspace) = setup();
    let root = peers_root(&home, &workspace);
    fs::create_dir_all(&root).unwrap();

    let now = now_ms();
    let old_ns = now.saturating_sub(EVENT_TTL_MS + 3_600_000) * 1_000_000;
    let old = write_event_with_ns(
        &root,
        "s1",
        "one",
        "note",
        None,
        serde_json::json!({"text":"old"}),
        old_ns,
    )
    .unwrap();
    let a = write_event_with_ns(
        &root,
        "s1",
        "one",
        "note",
        None,
        serde_json::json!({"text":"a"}),
        (now - 1000) * 1_000_000,
    )
    .unwrap();
    let b = write_event_with_ns(
        &root,
        "s2",
        "two",
        "plan",
        None,
        serde_json::json!({"text":"plan b"}),
        (now - 900) * 1_000_000,
    )
    .unwrap();
    let c = write_event_with_ns(
        &root,
        "s1",
        "one",
        "edit",
        None,
        serde_json::json!({"paths":[]}),
        (now - 800) * 1_000_000,
    )
    .unwrap();
    assert!(a.id < b.id && b.id < c.id, "IDs must sort chronologically");

    // Corrupt event files are tolerated and skipped.
    let bucket = dot_code::peering::events::events_dir(&root)
        .join(dot_code::peering::events::bucket_name(now - 1000));
    fs::write(bucket.join("corrupt.json"), b"{not json").unwrap();

    let all = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: None,
            from: None,
        },
    );
    assert!(all.iter().any(|event| event.id == a.id));
    assert!(all.iter().any(|event| event.id == b.id));
    assert!(all.iter().any(|event| event.id == c.id));

    let since_a = query_events(
        &root,
        &EventQuery {
            since: Some(a.id.clone()),
            limit: 0,
            kind: None,
            from: None,
        },
    );
    assert!(since_a.iter().all(|event| event.id > a.id));
    assert!(since_a.iter().any(|event| event.id == b.id));
    assert!(since_a.iter().any(|event| event.id == c.id));

    let edits = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: Some("edit".into()),
            from: None,
        },
    );
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].id, c.id);
    let from_s1 = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: None,
            from: Some("s1".into()),
        },
    );
    assert!(from_s1.iter().all(|event| event.from == "s1"));

    assert!(summarize_event(&b).contains("plan b"));
    assert!(cleanup_events(&root, now) >= 1);
    let after = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: None,
            from: None,
        },
    );
    assert!(!after.iter().any(|event| event.id == old.id));

    let _ = temp;
}

#[test]
fn names_plans_broadcasts_and_persistent_message_history() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let mut a = open_session(&home, &workspace, &dirs, "session-aaaa");
    let mut b = open_session(&home, &workspace, &dirs, "session-bbbb");
    let _c = open_session(&home, &workspace, &dirs, "session-cccc");

    a.set_label(Some("parser"), Some("refactor parser"))
        .unwrap();
    b.set_label(Some("planner"), None).unwrap();
    a.write_plan("rewrite parser").unwrap();

    let members = list_members(&home, &workspace);
    let parser = resolve_member(&members, "parser").unwrap();
    assert_eq!(parser.session_id, "session-aaaa");
    assert_eq!(parser.role, "refactor parser");
    assert!(resolve_member(&members, "session-b").unwrap().session_id == "session-bbbb");

    // Send by name, and broadcast to everyone.
    send_message(
        &home,
        &workspace,
        "session-aaaa",
        "planner",
        "keep off parser.rs",
    )
    .unwrap();
    send_message(&home, &workspace, "session-aaaa", "all", "sync at 10:00").unwrap();

    let capture = b.capture();
    assert!(capture.digest.contains("parser"));
    assert!(capture.digest.contains("rewrite parser"));
    assert!(capture.digest.contains("keep off parser.rs"));
    assert!(capture.digest.contains("sync at 10:00"));
    assert_eq!(capture.message_ids.len(), 2);
    b.ack_capture(&capture);

    // Digest does not repeat already-seen messages, but history persists.
    let next = b.capture();
    assert!(!next.digest.contains("keep off parser.rs"));
    assert!(!next.digest.contains("sync at 10:00"));
    assert_eq!(read_inbox(&home, &workspace, "session-bbbb").len(), 2);
    assert_eq!(read_inbox(&home, &workspace, "session-cccc").len(), 1);

    // CLI-style inbox read uses the same seen state and can mark messages read.
    let inbox = read_inbox(&home, &workspace, "session-cccc");
    assert_eq!(inbox.len(), 1);
    let seen = read_seen(&dirs.join("session-cccc"));
    assert!(!seen.message_read.contains(&inbox[0].id));
    mark_messages_read(&dirs.join("session-cccc"), &[inbox[0].id.clone()]).unwrap();
    assert!(
        read_seen(&dirs.join("session-cccc"))
            .message_read
            .contains(&inbox[0].id)
    );

    // Outbox is the plan source of truth; peer plan writes the file + event.
    let plan = update_plan(
        &home,
        &workspace,
        &dirs.join("session-bbbb"),
        "session-bbbb",
        "review tests",
    )
    .unwrap();
    assert_eq!(plan, "review tests");
    assert_eq!(
        fs::read_to_string(dirs.join("session-bbbb").join("outbox.md")).unwrap(),
        "review tests"
    );
    let plan_events = query_events(
        &peers_root(&home, &workspace),
        &EventQuery {
            since: None,
            limit: 0,
            kind: Some("plan".into()),
            from: Some("session-bbbb".into()),
        },
    );
    assert_eq!(plan_events.len(), 1);

    // Poisoned sessions are visible offline and no longer online.
    drop(a);
    let members = list_members(&home, &workspace);
    let a_member = members
        .iter()
        .find(|member| member.session_id == "session-aaaa")
        .unwrap();
    assert!(!PeerSession::online(a_member, now_ms()));

    // A label helper can rename without opening a live session.
    set_label(
        &home,
        &workspace,
        &dirs.join("session-cccc"),
        "session-cccc",
        Some("verifier"),
        None,
    )
    .unwrap();
    assert!(
        list_members(&home, &workspace)
            .iter()
            .any(|m| m.name == "verifier")
    );

    let _ = temp;
}

#[test]
fn digest_respects_fixed_budget_under_many_peers_and_events() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let mut observer = open_session(&home, &workspace, &dirs, "observer-0000");

    let mut peers = Vec::new();
    for i in 0..24 {
        let id = format!("peer-{i:04}");
        let mut session = open_session(&home, &workspace, &dirs, &id);
        session
            .set_label(
                Some(&format!("worker-{i}")),
                Some("a long role description for swarm testing"),
            )
            .unwrap();
        session
            .write_plan(&format!(
                "working on component {i} with a deliberately long plan line {}",
                "x".repeat(80)
            ))
            .unwrap();
        peers.push(session);
    }
    // Many messages addressed to the observer (DM + broadcast).
    for i in 0..20 {
        let from = &peers[i % peers.len()];
        from.send_message(
            "observer-0000",
            &format!("direct message {i} {}", "y".repeat(120)),
        )
        .unwrap();
        from.send_message("all", &format!("broadcast message {i} {}", "z".repeat(120)))
            .unwrap();
    }
    // Many edit events after the observer's cursor.
    for (i, peer) in peers.iter_mut().enumerate() {
        let mut watermark = peer.capture().watermark;
        fs::write(workspace.join(format!("f{i}.txt")), format!("change {i}\n")).unwrap();
        peer.publish_change(
            &mut watermark,
            record(&format!("f{i}.txt"), "--- a\n+++ b\n-old\n+new\n"),
        );
    }
    let capture = observer.capture();
    assert!(!capture.digest.is_empty());
    assert!(
        capture.digest.chars().count() <= 4000,
        "digest exceeded fixed budget: {} chars",
        capture.digest.chars().count()
    );
    assert!(
        capture.digest.contains("more"),
        "omissions must be explicit"
    );
    assert!(capture.digest.contains("peer log") || capture.digest.contains("peer inbox"));
    assert!(capture.digest.contains("online:"));
    assert!(capture.message_ids.len() <= 5);

    // Nothing is lost: everything omitted from the digest is queryable.
    assert_eq!(read_inbox(&home, &workspace, "observer-0000").len(), 40);
    let events = query_events(
        &peers_root(&home, &workspace),
        &EventQuery {
            since: None,
            limit: 0,
            kind: None,
            from: None,
        },
    );
    assert!(events.len() >= 24 + 24 + 40 + 24);

    drop(observer);
    let _ = temp;
}

#[test]
fn fifty_concurrent_sessions_use_one_event_field_without_locks() {
    let (temp, home, workspace) = setup();
    let dirs = temp.path().join("sessions");
    let home = Arc::new(home);
    let workspace = Arc::new(workspace);
    let dirs = Arc::new(dirs);
    let started = Instant::now();
    let mut handles = Vec::new();
    for i in 0..50 {
        let home = home.clone();
        let workspace = workspace.clone();
        let dirs = dirs.clone();
        handles.push(thread::spawn(move || {
            let id = format!("swarm-{i:04}");
            let mut session = open_session(&home, &workspace, &dirs, &id);
            session
                .set_label(Some(&format!("agent-{i}")), Some("swarm worker"))
                .unwrap();
            for round in 0..3 {
                let capture = session.capture();
                assert!(
                    capture.digest.chars().count() <= 4000,
                    "digest budget broken for {id} round {round}"
                );
                session.ack_capture(&capture);
                let mut watermark = capture.watermark;
                let path = format!("files/{i}.txt");
                fs::create_dir_all(workspace.join("files")).unwrap();
                let content = format!("agent {i} round {round}\n");
                fs::write(workspace.join(&path), &content).unwrap();
                session.publish_change(
                    &mut watermark,
                    ChangeRecord {
                        generation: 0,
                        timestamp_ms: 0,
                        paths: vec![PathChange {
                            path,
                            status: "modified".to_string(),
                            hash: None,
                        }],
                        summary: format!("round {round}"),
                        diff: String::new(),
                        tool: "bash".to_string(),
                        description: String::new(),
                    },
                );
                session
                    .send_message("all", &format!("agent {i} round {round} done"))
                    .unwrap();
            }
        }));
    }
    for handle in handles {
        handle.join().expect("worker thread panicked");
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(30),
        "swarm stress took {elapsed:?}"
    );

    let root = peers_root(&home, &workspace);
    let members = list_members(&home, &workspace);
    assert_eq!(members.len(), 50);
    assert!(
        members
            .iter()
            .all(|member| !PeerSession::online(member, now_ms()))
    );

    let events = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: Some("edit".into()),
            from: None,
        },
    );
    assert_eq!(events.len(), 150);
    let messages = query_events(
        &root,
        &EventQuery {
            since: None,
            limit: 0,
            kind: Some("message".into()),
            from: None,
        },
    );
    assert_eq!(messages.len(), 150);

    // A fresh observer still gets a bounded digest and can query everything.
    let mut observer = open_session(&home, &workspace, &dirs, "observer-final");
    let capture = observer.capture();
    assert!(capture.digest.chars().count() <= 4000);
    assert!(capture.digest.contains("more"));
    assert_eq!(read_inbox(&home, &workspace, "observer-final").len(), 150);
    assert!(
        read_inbox(&home, &workspace, "observer-final")
            .iter()
            .all(|m| m.from != "observer-final")
    );
    let _ = temp;
}
