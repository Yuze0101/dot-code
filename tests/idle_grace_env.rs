//! Isolated process test for the `DOT_CODE_SESSION_IDLE_GRACE_MS` override.
//!
//! This integration binary runs as its own process, so setting the env var
//! here cannot race tests that expect the default 5s grace.
use dot_code::app::host::{HostRequest, HostResponse, SessionHost};
use dot_code::app::protocol::AttachRequest;
use dot_code::host::{Config, Home};
use std::time::Duration;

#[test]
fn idle_grace_env_override_unloads_session_after_last_subscriber_leaves() {
    // SAFETY: this binary contains exactly one test; the variable is set
    // before the host is constructed and never mutated concurrently.
    unsafe {
        std::env::set_var("DOT_CODE_SESSION_IDLE_GRACE_MS", "150");
    }
    let temp = tempfile::tempdir().unwrap();
    let home = Home::at(temp.path().join("home"));
    home.ensure().unwrap();
    let mut host = SessionHost::new(home, Config::default(), Vec::new());
    assert_eq!(host.idle_unload_grace(), Duration::from_millis(150));

    let created = host
        .dispatch(HostRequest::CreateSession {
            cwd: temp.path().to_string_lossy().into_owned(),
            title: Some("env-grace".to_string()),
            tool: Some("bash".to_string()),
            model: None,
            effort: None,
            name: None,
            role: None,
        })
        .expect("create session");
    let HostResponse::Snapshot { snapshot } = created.response else {
        panic!("expected snapshot");
    };
    let id = snapshot.session_id;

    let attached = host
        .dispatch(HostRequest::Attach(AttachRequest {
            session_id: id.clone(),
            cursor: None,
            writer: false,
        }))
        .expect("attach");
    assert!(attached.subscriber.is_some());
    drop(attached);

    // While attached, the grace timer never unloads the session.
    std::thread::sleep(Duration::from_millis(200));
    let tick = host.tick();
    assert_eq!(tick.unloaded, 0);
    assert!(host.hosted_session_ids().contains(&id));

    host.dispatch(HostRequest::Detach {
        session_id: id.clone(),
    })
    .expect("detach");
    assert!(host.idle_session_ids().contains(&id));

    std::thread::sleep(Duration::from_millis(30));
    let early = host.tick();
    assert_eq!(early.unloaded, 0, "grace period has not elapsed yet");
    assert!(host.hosted_session_ids().contains(&id));

    std::thread::sleep(Duration::from_millis(180));
    let expired = host.tick();
    assert_eq!(expired.unloaded, 1);
    assert!(!host.hosted_session_ids().contains(&id));
}
