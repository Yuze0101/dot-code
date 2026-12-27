//! Exercise multiple actions on a single worker pipe, unlike host-side inspect.
use anyhow::{Result, ensure};
use dot_code::protocol::{
    self as wire, Action, Host, JobInfo, JobLifetime, Reply, Request, Worker,
};
use std::process::{Command, Stdio};

fn send(out: &mut impl std::io::Write, msg: &Host<'_>) -> Result<()> {
    out.write_all(&wire::encode(msg, wire::HOST_LIMIT)?)?;
    Ok(())
}

#[test]
fn inspect_and_check_do_not_affect_the_live_notebook() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot-code-javascript"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    send(
        &mut input,
        &Host::Initialize {
            protocol: wire::VERSION,
            check_only: false,
        },
    )?;
    let cases = [
        (Action::Inspect, "globalThis.secret=42", 0, "42"),
        (Action::Eval, "const x=7; typeof secret", 0, "undefined"),
        (
            Action::Inspect,
            "new Promise(()=>{})",
            1,
            "Unresolved promise",
        ),
        (Action::Eval, "x", 0, "7"),
    ];
    for (i, (action, code, _, _)) in cases.iter().enumerate() {
        send(
            &mut input,
            &Host::Execute {
                action: *action,
                code: (*code).into(),
                description: "test".into(),
                table_path: None,
                output: dir.path().join(i.to_string()).to_string_lossy(),
                env: vec![],
            },
        )?;
    }
    send(
        &mut input,
        &Host::Check {
            code: "const broken=".into(),
        },
    )?;
    drop(input);
    let result = child.wait_with_output()?;
    ensure!(result.status.success());
    let mut pipe = result.stdout.as_slice();
    let mut frame = vec![];
    let mut next = || -> Result<Worker> {
        ensure!(wire::receive(&mut pipe, &mut frame)?);
        Ok(serde_json::from_slice(&frame)?)
    };
    ensure!(matches!(next()?, Worker::Ready { .. }));
    for (i, (_, _, expected, text)) in cases.into_iter().enumerate() {
        ensure!(
            matches!(next()?,Worker::Completed{status,..} if status==expected),
            "case {i}"
        );
        ensure!(std::fs::read_to_string(dir.path().join(i.to_string()))?.contains(text));
    }
    ensure!(matches!(next()?,Worker::Diagnostics{errors} if !errors.is_empty()));
    Ok(())
}

#[test]
fn managed_job_helpers_speak_the_job_protocol() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot-code-javascript"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let mut pipe = stdout;
    let mut frame = Vec::new();
    let mut next = |pipe: &mut std::process::ChildStdout| -> Result<Worker> {
        ensure!(wire::receive(pipe, &mut frame)?);
        Ok(serde_json::from_slice(&frame)?)
    };
    send(
        &mut input,
        &Host::Initialize {
            protocol: wire::VERSION,
            check_only: false,
        },
    )?;
    ensure!(matches!(next(&mut pipe)?, Worker::Ready { .. }));

    // Run one eval; serve the worker's Job requests with scripted replies.
    let mut run_cell = |code: &str,
                        pipe: &mut std::process::ChildStdout,
                        reply: &mut dyn FnMut(Request) -> Reply|
     -> Result<String> {
        let output = dir.path().join(format!("cell-{}.txt", code.len()));
        send(
            &mut input,
            &Host::Execute {
                action: Action::Eval,
                code: code.into(),
                description: "job test".into(),
                table_path: None,
                output: output.to_string_lossy(),
                env: vec![],
            },
        )?;
        loop {
            match next(pipe)? {
                Worker::Job { request } => {
                    let result = reply(request);
                    send(&mut input, &Host::JobResult { result })?;
                }
                Worker::Completed { status, .. } => {
                    let text = std::fs::read_to_string(&output).unwrap_or_default();
                    ensure!(status == 0, "cell failed ({status}): {text}");
                    return Ok(text);
                }
                other => anyhow::bail!("unexpected frame {other:?}"),
            }
        }
    };

    let mut seen_spawn = false;
    let out = run_cell(
        "spawn('sh', ['-c', 'echo hi; exit 4'], 5, 'session')",
        &mut pipe,
        &mut |request| match request {
            Request::Spawn {
                program,
                args,
                timeout_s,
                lifetime,
            } => {
                assert!(program == "sh", "program={program}");
                assert!(args == ["-c", "echo hi; exit 4"], "args={args:?}");
                assert!(timeout_s == 5, "timeout={timeout_s}");
                assert!(lifetime == JobLifetime::Session, "lifetime={lifetime:?}");
                seen_spawn = true;
                Reply::Spawned(7)
            }
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(seen_spawn && out.trim() == "7", "out={out}");

    let out = run_cell("wait(7, 250)", &mut pipe, &mut |request| match request {
        Request::Await {
            id: 7,
            timeout_ms: Some(250),
        } => Reply::Pending { pending: true },
        other => panic!("unexpected request {other:?}"),
    })?;
    ensure!(out.contains("pending"), "out={out}");

    let out = run_cell("wait(7, 250)", &mut pipe, &mut |request| match request {
        Request::Await {
            id: 7,
            timeout_ms: Some(250),
        } => Reply::Collected {
            code: 4,
            output: "hi\n".into(),
        },
        other => panic!("unexpected request {other:?}"),
    })?;
    ensure!(out.contains("\"code\":4"), "out={out}");
    ensure!(out.contains("hi"), "out={out}");

    let out = run_cell("wait(7)", &mut pipe, &mut |request| match request {
        Request::Await {
            id: 7,
            timeout_ms: None,
        } => Reply::Collected {
            code: 0,
            output: "blocking\n".into(),
        },
        other => panic!("unexpected request {other:?}"),
    })?;
    ensure!(out.contains("\"code\":0"), "out={out}");
    ensure!(out.contains("blocking"), "out={out}");

    let out = run_cell("jobs()", &mut pipe, &mut |request| match request {
        Request::List => Reply::Jobs(vec![JobInfo {
            id: 7,
            command: "sh -c 'echo hi'".into(),
            state: "exited".into(),
            lifetime: JobLifetime::Session,
            elapsed_s: 1,
            exit_code: Some(4),
            output: "/tmp/j0007.out".into(),
        }]),
        other => panic!("unexpected request {other:?}"),
    })?;
    ensure!(out.contains("\"command\":\"sh -c 'echo hi'\""), "out={out}");
    ensure!(out.contains("\"lifetime\":\"session\""), "out={out}");
    ensure!(out.contains("\"exit_code\":4"), "out={out}");

    let out = run_cell("tail(7, 5)", &mut pipe, &mut |request| match request {
        Request::Tail { id: 7, lines } => {
            assert!(lines == Some(5), "lines={lines:?}");
            Reply::Tail {
                text: "last line".into(),
                truncated: false,
            }
        }
        other => panic!("unexpected request {other:?}"),
    })?;
    ensure!(out.trim() == "last line", "out={out}");

    drop(input);
    let status = child.wait()?;
    ensure!(status.success());
    Ok(())
}
