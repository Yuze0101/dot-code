//! Exercise managed job helpers exposed by the Bash worker.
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
fn bash_job_helpers_speak_the_job_protocol() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot-code-bash"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    let mut pipe = child.stdout.take().expect("piped stdout");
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
    match next(&mut pipe)? {
        Worker::Ready {
            name, capabilities, ..
        } => {
            ensure!(name == "bash", "name={name}");
            ensure!(!capabilities.persistent);
            ensure!(capabilities.managed_jobs);
        }
        other => anyhow::bail!("unexpected init frame {other:?}"),
    }

    let mut run_cell = |name: &str,
                        code: &str,
                        pipe: &mut std::process::ChildStdout,
                        reply: &mut dyn FnMut(Request) -> Reply|
     -> Result<(i32, String)> {
        let output = dir.path().join(format!("cell-{name}.txt"));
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
                    return Ok((status, text));
                }
                other => anyhow::bail!("unexpected frame {other:?}"),
            }
        }
    };

    let mut seen_spawn = false;
    let (status, out) = run_cell(
        "spawn",
        "job spawn --session --timeout 5 -- sh -c 'echo hi; exit 4'",
        &mut pipe,
        &mut |request| match request {
            Request::Spawn {
                program,
                args,
                timeout_s,
                lifetime,
            } => {
                assert_eq!(program, "sh");
                assert_eq!(args, ["-c", "echo hi; exit 4"]);
                assert_eq!(timeout_s, 5);
                assert_eq!(lifetime, JobLifetime::Session);
                seen_spawn = true;
                Reply::Spawned(7)
            }
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(seen_spawn && status == 0 && out.trim() == "7", "out={out}");

    let (status, out) = run_cell(
        "poll",
        "job poll 7",
        &mut pipe,
        &mut |request| match request {
            Request::Poll { id: 7 } => Reply::Finished(false),
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(status == 0 && out.trim() == "false", "out={out}");

    let (status, out) = run_cell(
        "wait-timeout",
        "job wait 7 250",
        &mut pipe,
        &mut |request| match request {
            Request::Await {
                id: 7,
                timeout_ms: Some(250),
            } => Reply::Pending { pending: true },
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(
        status == 124 && out.trim() == "pending",
        "status={status} out={out}"
    );

    let (status, out) = run_cell(
        "wait",
        "job wait 7",
        &mut pipe,
        &mut |request| match request {
            Request::Await {
                id: 7,
                timeout_ms: None,
            } => Reply::Collected {
                code: 4,
                output: "hi\n".into(),
            },
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(status == 4 && out == "hi\n", "status={status} out={out}");

    let (status, out) = run_cell(
        "list",
        "job list",
        &mut pipe,
        &mut |request| match request {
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
        },
    )?;
    ensure!(status == 0, "status={status}");
    ensure!(
        out.contains("\"command\": \"sh -c 'echo hi'\""),
        "out={out}"
    );
    ensure!(out.contains("\"lifetime\": \"session\""), "out={out}");
    ensure!(out.contains("\"exit_code\": 4"), "out={out}");

    let (status, out) = run_cell(
        "tail",
        "job tail 7 5",
        &mut pipe,
        &mut |request| match request {
            Request::Tail { id: 7, lines } => {
                assert_eq!(lines, Some(5));
                Reply::Tail {
                    text: "last line".into(),
                    truncated: false,
                }
            }
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(status == 0 && out.trim() == "last line", "out={out}");

    let (status, out) = run_cell(
        "cancel",
        "job cancel 7",
        &mut pipe,
        &mut |request| match request {
            Request::Cancel { id: 7 } => Reply::Cancelled,
            other => panic!("unexpected request {other:?}"),
        },
    )?;
    ensure!(status == 0 && out.trim() == "cancelled", "out={out}");

    let (status, out) =
        run_cell(
            "defaults",
            "job spawn echo hi",
            &mut pipe,
            &mut |request| match request {
                Request::Spawn {
                    program,
                    args,
                    timeout_s,
                    lifetime,
                } => {
                    assert_eq!(program, "echo");
                    assert_eq!(args, ["hi"]);
                    assert_eq!(timeout_s, 120);
                    assert_eq!(lifetime, JobLifetime::Turn);
                    Reply::Spawned(8)
                }
                other => panic!("unexpected request {other:?}"),
            },
        )?;
    ensure!(status == 0 && out.trim() == "8", "out={out}");

    let (status, out) = run_cell("help", "job help", &mut pipe, &mut |_| {
        panic!("job help must not call the host")
    })?;
    ensure!(
        status == 0 && out.contains("usage: job") && out.contains("spawn [--session]"),
        "out={out}"
    );

    drop(input);
    let status = child.wait()?;
    ensure!(status.success());
    Ok(())
}
