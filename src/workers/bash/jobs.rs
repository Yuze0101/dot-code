//! Managed-job bridge for the Bash worker.
//!
//! The host serves `Worker::Job` frames while an execute is in flight. Bash
//! scripts reach the supervisor through a loopback relay thread and the
//! `--job-client` mode of this same binary, invoked by the injected `job`
//! shell function.
use crate::protocol::{self as wire, Host, JobLifetime, Reply, Request, Worker};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env,
    io::{self, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use uuid::Uuid;

pub const CLIENT_ARG: &str = "--job-client";

const USAGE: &str = "\
usage: job <command> [args...]

  spawn [--session] [--timeout SECS] [--] PROGRAM [ARGS...]
        start a managed job; prints its id (default lifetime: turn, timeout: 120s, 0 = none)
  wait ID [TIMEOUT_MS]
        print combined output and exit with the job code; prints `pending` and exits 124
        when TIMEOUT_MS expires while the job is still running
  poll ID
        print `true` when the job is finished, otherwise `false`
  tail ID [LINES]
        print the last LINES of combined output (default 80)
  list  print all known jobs as a JSON array
  cancel ID
        cancel the job's process group
";

#[derive(Serialize, Deserialize)]
struct RelayRequest {
    token: String,
    request: Request,
}

pub struct Relay {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Relay {
    pub fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let token = Uuid::new_v4().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let expected = token.clone();
        let handle = thread::spawn(move || serve(&listener, &flag, &expected));
        Ok(Self {
            addr,
            token,
            stop,
            handle: Some(handle),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(listener: &TcpListener, stop: &AtomicBool, token: &str) {
    let mut request_buf = Vec::new();
    let mut reply_buf = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let result = (|| -> Result<()> {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    request_buf.clear();
                    ensure!(
                        wire::receive(&mut stream, &mut request_buf)?,
                        "job client closed"
                    );
                    let RelayRequest {
                        token: got,
                        request,
                    } = serde_json::from_slice::<RelayRequest>(&request_buf)?;
                    ensure!(got == token, "Managed job relay rejected a bad token");
                    let request = match request {
                        Request::Spawn {
                            program,
                            args,
                            timeout_s,
                            lifetime,
                        } => {
                            let (program, args) = wire::worker::resolve(&program, args)?;
                            Request::Spawn {
                                program,
                                args,
                                timeout_s,
                                lifetime,
                            }
                        }
                        other => other,
                    };
                    wire::send(io::stdout().lock(), &Worker::Job { request })?;
                    reply_buf.clear();
                    ensure!(
                        wire::receive(io::stdin().lock(), &mut reply_buf)?,
                        "host closed"
                    );
                    let reply = match serde_json::from_slice::<Host>(&reply_buf)? {
                        Host::JobResult { result } => result,
                        _ => bail!("Unexpected host message"),
                    };
                    stream.write_all(&wire::encode(&reply, wire::HOST_LIMIT)?)?;
                    Ok(())
                })();
                if let Err(error) = result {
                    let reply = Reply::Error {
                        error: error.to_string(),
                    };
                    if let Ok(frame) = wire::encode(&reply, wire::HOST_LIMIT) {
                        let _ = stream.write_all(&frame);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => break,
        }
    }
}

fn number(text: &str, what: &str) -> Result<u64> {
    text.parse::<u64>()
        .with_context(|| format!("Invalid {what}: {text}"))
}

fn parse(args: &[String]) -> Result<Option<Request>> {
    let Some(command) = args.first() else {
        return Ok(None);
    };
    match command.as_str() {
        "help" | "-h" | "--help" => Ok(None),
        "spawn" => {
            let mut lifetime = JobLifetime::Turn;
            let mut timeout_s = 120;
            let mut index = 1;
            while index < args.len() {
                let arg = args[index].as_str();
                match arg {
                    "--session" => lifetime = JobLifetime::Session,
                    "--turn" => lifetime = JobLifetime::Turn,
                    "--" => {
                        index += 1;
                        break;
                    }
                    "--timeout" => {
                        index += 1;
                        let value = args.get(index).context("Missing value after --timeout")?;
                        timeout_s = number(value, "timeout")?;
                    }
                    _ if arg.starts_with("--timeout=") => {
                        timeout_s = number(&arg["--timeout=".len()..], "timeout")?;
                    }
                    _ if arg.starts_with('-') => bail!("Unknown spawn option {arg}"),
                    _ => break,
                }
                index += 1;
            }
            let program = args.get(index).context("Missing spawn program")?.clone();
            let program_args = args[index + 1..].to_vec();
            Ok(Some(Request::Spawn {
                program,
                args: program_args,
                timeout_s,
                lifetime,
            }))
        }
        "wait" => {
            let id = number(args.get(1).context("Missing job id")?, "job id")?;
            let timeout_ms = match args.get(2) {
                Some(value) => Some(number(value, "timeout_ms")?),
                None => None,
            };
            Ok(Some(Request::Await { id, timeout_ms }))
        }
        "poll" => {
            let id = number(args.get(1).context("Missing job id")?, "job id")?;
            Ok(Some(Request::Poll { id }))
        }
        "tail" => {
            let id = number(args.get(1).context("Missing job id")?, "job id")?;
            let lines = match args.get(2) {
                Some(value) => Some(number(value, "line count")?),
                None => None,
            };
            Ok(Some(Request::Tail { id, lines }))
        }
        "list" => Ok(Some(Request::List)),
        "cancel" => {
            let id = number(args.get(1).context("Missing job id")?, "job id")?;
            Ok(Some(Request::Cancel { id }))
        }
        other => bail!("Unknown job command {other}\n{USAGE}"),
    }
}

fn emit(reply: Reply) -> Result<i32> {
    match reply {
        Reply::Spawned(id) => {
            println!("{id}");
            Ok(0)
        }
        Reply::Finished(done) => {
            println!("{done}");
            Ok(0)
        }
        Reply::Collected { code, output } => {
            print!("{output}");
            if !output.is_empty() && !output.ends_with('\n') {
                println!();
            }
            io::stdout().flush()?;
            Ok(if code < 0 { 1 } else { code.min(255) })
        }
        Reply::Pending { pending } => {
            if pending {
                println!("pending");
                Ok(124)
            } else {
                Ok(0)
            }
        }
        Reply::Cancelled => {
            println!("cancelled");
            Ok(0)
        }
        Reply::Jobs(jobs) => {
            println!("{}", serde_json::to_string_pretty(&jobs)?);
            Ok(0)
        }
        Reply::Tail { text, truncated } => {
            if !text.is_empty() {
                print!("{text}");
                if !text.ends_with('\n') {
                    println!();
                }
            }
            if truncated {
                println!("[truncated; full output is in the job output file]");
            }
            Ok(0)
        }
        Reply::Error { error } => {
            eprintln!("{error}");
            Ok(1)
        }
    }
}

pub fn client(args: &[String]) -> Result<i32> {
    let request = match parse(args)? {
        Some(request) => request,
        None => {
            print!("{USAGE}");
            return Ok(0);
        }
    };
    let addr = env::var("DOT_CODE_BASH_JOB_ADDR")
        .context("Managed job helpers require the Bash worker environment")?;
    let token = env::var("DOT_CODE_BASH_JOB_TOKEN")
        .context("Managed job helpers require the Bash worker environment")?;
    let mut stream = TcpStream::connect(&addr)
        .with_context(|| format!("Cannot connect to managed job relay at {addr}"))?;
    let rpc = RelayRequest { token, request };
    stream.write_all(&wire::encode(&rpc, wire::WORKER_LIMIT)?)?;
    let mut buf = Vec::new();
    ensure!(
        wire::receive(&mut stream, &mut buf)?,
        "Managed job relay closed"
    );
    let reply: Reply = serde_json::from_slice(&buf)?;
    emit(reply)
}
