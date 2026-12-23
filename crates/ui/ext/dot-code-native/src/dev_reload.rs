use dot_code_server::{Client, ReloadLock, build_file, socket_path, source_fingerprint};
use serde_json::Value;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const ENV_ENABLE: &str = "DOT_CODE_DEV_RELOAD";
const LOG_PREFIX: &str = "dot-code dev reload";
const TICK: Duration = Duration::from_secs(1);
const DEBOUNCE: Duration = Duration::from_millis(300);
const BUSY_POLL: Duration = Duration::from_millis(250);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(8);
const SPAWN_VERIFY_WAIT: Duration = Duration::from_secs(5);
const MAX_BUILD_LOG_BYTES: usize = 4000;

static WATCHER: Once = Once::new();
static WATCHER_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Enabled,
    Disabled(&'static str),
}

pub(crate) fn evaluate_gate(
    debug_build: bool,
    repo_root: Option<&Path>,
    override_value: Option<&str>,
    headless_or_test: bool,
) -> Gate {
    if !debug_build {
        return Gate::Disabled("release build");
    }
    let Some(root) = repo_root else {
        return Gate::Disabled("repository root not found");
    };
    if !is_repo_root(root) {
        return Gate::Disabled("repository sources missing");
    }
    match override_value
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("0") | Some("false") | Some("off") => {
            return Gate::Disabled("disabled by DOT_CODE_DEV_RELOAD");
        }
        Some("1") | Some("true") | Some("on") => return Gate::Enabled,
        _ => {}
    }
    if headless_or_test {
        return Gate::Disabled("test or headless run");
    }
    Gate::Enabled
}

fn is_repo_root(root: &Path) -> bool {
    root.join("Cargo.toml").is_file()
        && root.join("crates/core/src").is_dir()
        && root.join("crates/host/src").is_dir()
        && root.join("crates/server/src/server.rs").is_file()
        && root.join("crates/cli/Cargo.toml").is_file()
}

fn compile_time_repo_root() -> Option<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .ancestors()
        .skip(1)
        .find(|dir| is_repo_root(dir))
        .map(Path::to_path_buf)
}

fn running_under_test_or_headless() -> bool {
    if cfg!(test) {
        return true;
    }
    env::args_os().skip(1).any(|arg| {
        let text = arg.to_string_lossy();
        text == "--headless" || text == "test"
    })
}

pub(crate) fn maybe_start(home: PathBuf) {
    if cfg!(test) {
        return;
    }
    let repo_root = compile_time_repo_root();
    let override_value = env::var(ENV_ENABLE).ok();
    let gate = evaluate_gate(
        cfg!(debug_assertions),
        repo_root.as_deref(),
        override_value.as_deref(),
        running_under_test_or_headless(),
    );
    if !matches!(gate, Gate::Enabled) {
        return;
    }
    let Some(repo_root) = repo_root else {
        return;
    };
    WATCHER.call_once(|| {
        let spawned = thread::Builder::new()
            .name("dot-code-dev-reload".to_string())
            .spawn(move || run_watcher(home, repo_root));
        if spawned.is_ok() {
            WATCHER_STARTED.store(true, Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
pub(crate) fn watcher_started() -> bool {
    WATCHER_STARTED.load(Ordering::SeqCst)
}

fn log(message: impl AsRef<str>) {
    eprintln!("{LOG_PREFIX}: {}", message.as_ref());
}

fn run_watcher(home: PathBuf, repo_root: PathBuf) {
    let mut supervisor = Supervisor::real(home, repo_root);
    let mut last_source: Option<String> = None;
    loop {
        thread::sleep(TICK);
        let Ok(current) = source_fingerprint(supervisor.repo_root()) else {
            continue;
        };
        if last_source.as_ref() != Some(&current) {
            last_source = Some(current.clone());
            thread::sleep(DEBOUNCE);
            let Ok(confirmed) = source_fingerprint(supervisor.repo_root()) else {
                last_source = None;
                continue;
            };
            if confirmed != current {
                last_source = None;
                continue;
            }
        }
        supervisor.reconcile(&current);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServerInfo {
    build_id: String,
    busy: bool,
    busy_reason: Option<String>,
    stopping: bool,
    shutdown_requested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Probe {
    Running(ServerInfo),
    Absent,
    Legacy,
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Current,
    NoServer,
    Migrated,
    Busy,
    Superseded,
    Restarted,
    Failed(String),
}

trait Builder: Send + Sync {
    fn build(&self) -> Result<PathBuf, String>;
}

trait ServerControl: Send + Sync {
    fn probe(&self) -> Probe;
    fn shutdown_if_idle(&self) -> Result<(), String>;
    fn wait_socket_closed(&self, timeout: Duration) -> bool;
    fn spawn(&self, binary: &Path, lock: &ReloadLock) -> Result<(), String>;
    fn build_file_id(&self) -> Result<String, String>;
}

struct CargoBuilder {
    repo_root: PathBuf,
}

impl CargoBuilder {
    fn default_binary(&self) -> Option<PathBuf> {
        let target_dir = env::var_os("CARGO_TARGET_DIR")
            .filter(|value| !value.is_empty())
            .map(|value| {
                let path = PathBuf::from(value);
                if path.is_absolute() {
                    path
                } else {
                    self.repo_root.join(path)
                }
            })
            .unwrap_or_else(|| self.repo_root.join("target"));
        let candidate = target_dir.join("debug").join("dot-code");
        candidate.is_file().then_some(candidate)
    }
}

fn cargo_executable() -> OsString {
    env::var_os("CARGO")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| OsString::from("cargo"))
}

fn tail(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let start = text.len() - limit;
    let start = text
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| *index >= start)
        .unwrap_or(start);
    text[start..].to_string()
}

impl Builder for CargoBuilder {
    fn build(&self) -> Result<PathBuf, String> {
        let output = Command::new(cargo_executable())
            .args([
                "build",
                "-p",
                "dot-code-cli",
                "--bin",
                "dot-code",
                "--message-format=json",
            ])
            .current_dir(&self.repo_root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|error| format!("cannot run cargo build: {error}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let mut diagnostics = String::new();
        let mut executable: Option<PathBuf> = None;
        for line in stdout.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match value.get("reason").and_then(Value::as_str) {
                Some("compiler-message") => {
                    if let Some(rendered) = value
                        .get("message")
                        .and_then(|message| message.get("rendered"))
                        .and_then(Value::as_str)
                    {
                        diagnostics.push_str(rendered);
                    }
                }
                Some("compiler-artifact") => {
                    let target = value.get("target");
                    let name = target
                        .and_then(|target| target.get("name"))
                        .and_then(Value::as_str);
                    let is_bin = target
                        .and_then(|target| target.get("kind"))
                        .and_then(Value::as_array)
                        .is_some_and(|kinds| kinds.iter().any(|kind| kind.as_str() == Some("bin")));
                    if name == Some("dot-code")
                        && is_bin
                        && let Some(path) = value.get("executable").and_then(Value::as_str)
                    {
                        executable = Some(PathBuf::from(path));
                    }
                }
                _ => {}
            }
        }
        if !output.status.success() {
            let mut combined = diagnostics;
            if !stderr.trim().is_empty() {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(stderr.trim());
            }
            if combined.trim().is_empty() {
                combined = stdout.to_string();
            }
            return Err(format!(
                "cargo build failed ({}): {}",
                output.status,
                tail(combined.trim(), MAX_BUILD_LOG_BYTES)
            ));
        }
        let binary = executable
            .or_else(|| self.default_binary())
            .ok_or_else(|| "cargo build did not report the dot-code binary".to_string())?;
        if !binary.is_file() {
            return Err(format!(
                "built server binary {} is missing",
                binary.display()
            ));
        }
        Ok(binary)
    }
}

struct RealServerControl {
    root: PathBuf,
    client: Client,
}

fn is_unavailable(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("connection refused")
        || lower.contains("no such file")
        || lower.contains("connection reset")
        || lower.contains("server closed the connection")
        || lower.contains("broken pipe")
}

fn parse_server_info(value: &Value) -> Result<ServerInfo, String> {
    let build_id = value
        .get("buildId")
        .and_then(Value::as_str)
        .ok_or_else(|| "server_info is missing buildId".to_string())?
        .to_string();
    let busy = value.get("busy").and_then(Value::as_bool).unwrap_or(false);
    let busy_reason = value
        .get("busyReason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let stopping = value
        .get("stopping")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let shutdown_requested = value
        .get("shutdownRequested")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(ServerInfo {
        build_id,
        busy,
        busy_reason,
        stopping,
        shutdown_requested,
    })
}

impl ServerControl for RealServerControl {
    fn probe(&self) -> Probe {
        match self
            .client
            .call_existing("server_info", Value::Array(Vec::new()))
        {
            Ok(value) => match parse_server_info(&value) {
                Ok(info) => Probe::Running(info),
                Err(error) => Probe::Error(error),
            },
            Err(error) if error.contains("unknown method") => Probe::Legacy,
            Err(error) if is_unavailable(&error) => Probe::Absent,
            Err(error) => Probe::Error(error),
        }
    }

    fn shutdown_if_idle(&self) -> Result<(), String> {
        self.client
            .call_existing("shutdown_if_idle", Value::Array(Vec::new()))
            .map(|_| ())
    }

    fn wait_socket_closed(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if !socket_path(&self.root).exists() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn spawn(&self, binary: &Path, lock: &ReloadLock) -> Result<(), String> {
        lock.ensure_server(&self.root, binary)
    }

    fn build_file_id(&self) -> Result<String, String> {
        let path = build_file(&self.root);
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|error| format!("invalid server.build: {error}"))?;
        value
            .get("buildId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "server.build is missing buildId".to_string())
    }
}

struct Supervisor {
    root: PathBuf,
    repo_root: PathBuf,
    builder: Box<dyn Builder>,
    control: Box<dyn ServerControl>,
    failed_fingerprint: Option<String>,
    migrated_fingerprint: Option<String>,
}

impl Supervisor {
    fn real(home: PathBuf, repo_root: PathBuf) -> Self {
        let client = Client::new(home.clone(), format!("dev-reload-{}", std::process::id()));
        Self {
            root: home.clone(),
            repo_root: repo_root.clone(),
            builder: Box::new(CargoBuilder {
                repo_root: repo_root.clone(),
            }),
            control: Box::new(RealServerControl { root: home, client }),
            failed_fingerprint: None,
            migrated_fingerprint: None,
        }
    }

    fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    #[cfg(test)]
    fn new(
        root: PathBuf,
        repo_root: PathBuf,
        builder: Box<dyn Builder>,
        control: Box<dyn ServerControl>,
    ) -> Self {
        Self {
            root,
            repo_root,
            builder,
            control,
            failed_fingerprint: None,
            migrated_fingerprint: None,
        }
    }

    fn source_matches(&self, target: &str) -> bool {
        source_fingerprint(&self.repo_root).is_ok_and(|fingerprint| fingerprint == target)
    }

    fn reconcile(&mut self, target: &str) -> Outcome {
        match self.control.probe() {
            Probe::Running(info) if info.build_id == target => {
                self.failed_fingerprint = None;
                return Outcome::Current;
            }
            Probe::Absent => return Outcome::NoServer,
            Probe::Legacy => return self.migrate(target),
            Probe::Error(error) => return self.fail(format!("cannot inspect server: {error}")),
            Probe::Running(_) => {}
        }
        if self.failed_fingerprint.as_deref() == Some(target) {
            return Outcome::Failed("previous build failed for this source".to_string());
        }
        let lock = match ReloadLock::acquire(&self.root) {
            Ok(lock) => lock,
            Err(error) => return self.fail(format!("cannot lock reload: {error}")),
        };
        match self.control.probe() {
            Probe::Running(info) if info.build_id == target => {
                self.failed_fingerprint = None;
                return Outcome::Current;
            }
            Probe::Absent => return Outcome::NoServer,
            Probe::Legacy => return self.migrate_locked(target),
            Probe::Error(error) => return self.fail(format!("cannot inspect server: {error}")),
            Probe::Running(_) => {}
        }
        let binary = match self.builder.build() {
            Ok(binary) => binary,
            Err(error) => {
                self.failed_fingerprint = Some(target.to_string());
                return self.fail(format!("build failed for {target}: {error}"));
            }
        };
        if !self.source_matches(target) {
            return Outcome::Superseded;
        }
        let mut busy_notified = false;
        loop {
            match self.control.probe() {
                Probe::Running(info) if info.build_id == target => {
                    self.failed_fingerprint = None;
                    return Outcome::Current;
                }
                Probe::Running(info) if info.busy => {
                    if !busy_notified {
                        busy_notified = true;
                        let reason = info
                            .busy_reason
                            .unwrap_or_else(|| "active work".to_string());
                        log(format!("waiting for server to become idle: {reason}"));
                    }
                    if !self.source_matches(target) {
                        return Outcome::Superseded;
                    }
                    thread::sleep(BUSY_POLL);
                }
                Probe::Running(info) if info.stopping || info.shutdown_requested => {
                    if self.control.wait_socket_closed(Duration::from_millis(500)) {
                        break;
                    }
                }
                Probe::Running(_) => {
                    if !self.source_matches(target) {
                        return Outcome::Superseded;
                    }
                    match self.control.shutdown_if_idle() {
                        Ok(()) => {
                            if !self.control.wait_socket_closed(SHUTDOWN_WAIT) {
                                let reason = "server accepted shutdown but stayed busy".to_string();
                                log(reason.clone());
                                return Outcome::Busy;
                            }
                            break;
                        }
                        Err(error) if error.contains("busy") => {
                            if !busy_notified {
                                busy_notified = true;
                                log(format!("waiting for server to become idle: {error}"));
                            }
                            thread::sleep(BUSY_POLL);
                        }
                        Err(error) if error.contains("already shutting down") => {
                            if self.control.wait_socket_closed(Duration::from_millis(500)) {
                                break;
                            }
                        }
                        Err(error) if error.contains("unknown method") => {
                            return self.migrate_locked(target);
                        }
                        Err(error) => {
                            return self.fail(format!("shutdown request failed: {error}"));
                        }
                    }
                }
                Probe::Absent => break,
                Probe::Legacy => return self.migrate_locked(target),
                Probe::Error(error) => {
                    return self.fail(format!("cannot inspect server during reload: {error}"));
                }
            }
        }
        if let Err(error) = self.control.spawn(&binary, &lock) {
            return self.fail(format!(
                "cannot start rebuilt server {}: {error}",
                binary.display()
            ));
        }
        let deadline = Instant::now() + SPAWN_VERIFY_WAIT;
        loop {
            match self.control.probe() {
                Probe::Running(info) if info.build_id == target => break,
                Probe::Running(info) => {
                    return self.fail(format!(
                        "restarted server reports build {} instead of {target}",
                        info.build_id
                    ));
                }
                Probe::Legacy => {
                    return self.fail("restarted server does not support server_info");
                }
                Probe::Absent | Probe::Error(_) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(50));
                }
                Probe::Absent => return self.fail("rebuilt server did not start"),
                Probe::Error(error) => {
                    return self.fail(format!("rebuilt server is unreachable: {error}"));
                }
            }
        }
        match self.control.build_file_id() {
            Ok(id) if id == target => {
                self.failed_fingerprint = None;
                self.migrated_fingerprint = None;
                log(format!("restarted dot-code server for build {target}"));
                Outcome::Restarted
            }
            Ok(id) => self.fail(format!(
                "server.build reports build {id} instead of {target}"
            )),
            Err(error) => self.fail(format!("cannot verify server.build: {error}")),
        }
    }

    fn migrate(&mut self, target: &str) -> Outcome {
        if self.migrated_fingerprint.as_deref() == Some(target) {
            return Outcome::Migrated;
        }
        match ReloadLock::acquire(&self.root) {
            Ok(_lock) => self.migrate_locked(target),
            Err(error) => self.fail(format!("cannot lock reload: {error}")),
        }
    }

    fn migrate_locked(&mut self, target: &str) -> Outcome {
        if self.migrated_fingerprint.as_deref() == Some(target) {
            return Outcome::Migrated;
        }
        if self.failed_fingerprint.as_deref() == Some(target) {
            return Outcome::Failed("previous build failed for this source".to_string());
        }
        match self.builder.build() {
            Ok(binary) => {
                self.migrated_fingerprint = Some(target.to_string());
                log(format!(
                    "running server predates server_info; rebuilt {} for build {target}. Restart dot-code serve to activate it",
                    binary.display()
                ));
                Outcome::Migrated
            }
            Err(error) => {
                self.failed_fingerprint = Some(target.to_string());
                self.fail(format!(
                    "build failed for legacy server migration {target}: {error}"
                ))
            }
        }
    }

    fn fail(&mut self, message: impl Into<String>) -> Outcome {
        let message = message.into();
        log(message.clone());
        Outcome::Failed(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn fake_repo() -> tempfile::TempDir {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        for dir in [
            "crates/core/src",
            "crates/host/src",
            "crates/server/src",
            "crates/cli/src",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::write(root.join("crates/server/src/server.rs"), "// server\n").unwrap();
        for manifest in [
            "Cargo.toml",
            "crates/core/Cargo.toml",
            "crates/host/Cargo.toml",
            "crates/server/Cargo.toml",
            "crates/cli/Cargo.toml",
        ] {
            fs::write(root.join(manifest), "[package]\nname = \"x\"\n").unwrap();
        }
        repo
    }

    #[derive(Default)]
    struct FakeState {
        running: bool,
        build_id: String,
        busy: bool,
        busy_reason: Option<String>,
        legacy: bool,
        builds: usize,
        spawns: usize,
        shutdowns: usize,
        busy_refusals: usize,
        spawned_while_busy: bool,
        build_error: Option<String>,
        build_delay: Duration,
        binary: PathBuf,
    }

    struct FakeBuilder {
        repo_root: PathBuf,
        state: Arc<Mutex<FakeState>>,
    }

    impl Builder for FakeBuilder {
        fn build(&self) -> Result<PathBuf, String> {
            let delay = {
                let mut state = self.state.lock().unwrap();
                state.builds += 1;
                state.build_delay
            };
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            if let Some(error) = self.state.lock().unwrap().build_error.clone() {
                return Err(error);
            }
            let fingerprint =
                source_fingerprint(&self.repo_root).map_err(|error| error.to_string())?;
            let binary = self.state.lock().unwrap().binary.clone();
            fs::write(&binary, fingerprint).map_err(|error| error.to_string())?;
            Ok(binary)
        }
    }

    struct FakeControl {
        state: Arc<Mutex<FakeState>>,
    }

    impl ServerControl for FakeControl {
        fn probe(&self) -> Probe {
            let state = self.state.lock().unwrap();
            if state.legacy {
                return Probe::Legacy;
            }
            if !state.running {
                return Probe::Absent;
            }
            Probe::Running(ServerInfo {
                build_id: state.build_id.clone(),
                busy: state.busy,
                busy_reason: state.busy_reason.clone(),
                stopping: false,
                shutdown_requested: false,
            })
        }

        fn shutdown_if_idle(&self) -> Result<(), String> {
            let mut state = self.state.lock().unwrap();
            if state.legacy {
                return Err("unknown method: shutdown_if_idle".to_string());
            }
            if state.busy {
                state.busy_refusals += 1;
                return Err(format!(
                    "server is busy: {}",
                    state
                        .busy_reason
                        .clone()
                        .unwrap_or_else(|| "active work".to_string())
                ));
            }
            state.shutdowns += 1;
            state.running = false;
            Ok(())
        }

        fn wait_socket_closed(&self, _timeout: Duration) -> bool {
            !self.state.lock().unwrap().running
        }

        fn spawn(&self, binary: &Path, _lock: &ReloadLock) -> Result<(), String> {
            let build_id = fs::read_to_string(binary).map_err(|error| error.to_string())?;
            let mut state = self.state.lock().unwrap();
            state.spawns += 1;
            state.spawned_while_busy |= state.busy;
            state.running = true;
            state.build_id = build_id;
            Ok(())
        }

        fn build_file_id(&self) -> Result<String, String> {
            let state = self.state.lock().unwrap();
            if state.running {
                Ok(state.build_id.clone())
            } else {
                Err("server.build missing".to_string())
            }
        }
    }

    fn fake_supervisor(home: &Path, repo: &Path, state: Arc<Mutex<FakeState>>) -> Supervisor {
        Supervisor::new(
            home.to_path_buf(),
            repo.to_path_buf(),
            Box::new(FakeBuilder {
                repo_root: repo.to_path_buf(),
                state: Arc::clone(&state),
            }),
            Box::new(FakeControl {
                state: Arc::clone(&state),
            }),
        )
    }

    fn fake_state(home: &Path, build_id: &str) -> Arc<Mutex<FakeState>> {
        let binary = home.join("fake-dot-code");
        fs::write(&binary, build_id).unwrap();
        Arc::new(Mutex::new(FakeState {
            running: true,
            build_id: build_id.to_string(),
            binary,
            ..FakeState::default()
        }))
    }

    #[test]
    fn dev_gate_requires_debug_existing_repo_and_non_test_environment() {
        let repo = fake_repo();
        assert_eq!(
            evaluate_gate(false, Some(repo.path()), None, false),
            Gate::Disabled("release build")
        );
        assert_eq!(
            evaluate_gate(true, None, None, false),
            Gate::Disabled("repository root not found")
        );
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(
            evaluate_gate(true, Some(empty.path()), None, false),
            Gate::Disabled("repository sources missing")
        );
        assert_eq!(
            evaluate_gate(true, Some(repo.path()), None, true),
            Gate::Disabled("test or headless run")
        );
        assert_eq!(
            evaluate_gate(true, Some(repo.path()), Some("0"), false),
            Gate::Disabled("disabled by DOT_CODE_DEV_RELOAD")
        );
        assert_eq!(
            evaluate_gate(true, Some(repo.path()), Some("1"), true),
            Gate::Enabled
        );
        assert_eq!(
            evaluate_gate(true, Some(repo.path()), None, false),
            Gate::Enabled
        );
    }

    #[test]
    fn maybe_start_does_not_start_watcher_in_test_builds() {
        let home = tempfile::tempdir().unwrap();
        maybe_start(home.path().to_path_buf());
        assert!(!watcher_started());
    }

    #[test]
    fn build_failure_keeps_old_server_running_and_does_not_rebuild_until_source_changes() {
        let repo = fake_repo();
        let home = tempfile::tempdir().unwrap();
        let old_build = source_fingerprint(repo.path()).unwrap();
        let state = fake_state(home.path(), &old_build);
        state.lock().unwrap().build_error = Some("compiler exploded".to_string());
        fs::write(
            repo.path().join("crates/server/src/server.rs"),
            "// changed server\n",
        )
        .unwrap();
        let target = source_fingerprint(repo.path()).unwrap();
        let mut supervisor = fake_supervisor(home.path(), repo.path(), Arc::clone(&state));
        let first = supervisor.reconcile(&target);
        assert!(matches!(first, Outcome::Failed(error) if error.contains("compiler exploded")));
        {
            let state = state.lock().unwrap();
            assert!(state.running);
            assert_eq!(state.build_id, old_build);
            assert_eq!(state.shutdowns, 0);
            assert_eq!(state.spawns, 0);
            assert_eq!(state.builds, 1);
        }
        let second = supervisor.reconcile(&target);
        assert!(matches!(second, Outcome::Failed(_)));
        assert_eq!(state.lock().unwrap().builds, 1);
        fs::write(
            repo.path().join("crates/server/src/server.rs"),
            "// fixed server\n",
        )
        .unwrap();
        state.lock().unwrap().build_error = None;
        let new_target = source_fingerprint(repo.path()).unwrap();
        let outcome = supervisor.reconcile(&new_target);
        assert_eq!(outcome, Outcome::Restarted);
        let state = state.lock().unwrap();
        assert_eq!(state.builds, 2);
        assert_eq!(state.shutdowns, 1);
        assert_eq!(state.spawns, 1);
        assert_eq!(state.build_id, new_target);
    }

    #[test]
    fn busy_server_is_not_interrupted_and_reloads_after_work_finishes() {
        let repo = fake_repo();
        let home = tempfile::tempdir().unwrap();
        let old_build = source_fingerprint(repo.path()).unwrap();
        let state = fake_state(home.path(), &old_build);
        {
            let mut locked = state.lock().unwrap();
            locked.busy = true;
            locked.busy_reason = Some("session s1 is running".to_string());
        }
        fs::write(
            repo.path().join("crates/core/src/lib.rs"),
            "// changed core\n",
        )
        .unwrap();
        let target = source_fingerprint(repo.path()).unwrap();
        let release_state = Arc::clone(&state);
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(350));
            let mut locked = release_state.lock().unwrap();
            locked.busy = false;
            locked.busy_reason = None;
        });
        let mut supervisor = fake_supervisor(home.path(), repo.path(), Arc::clone(&state));
        let outcome = supervisor.reconcile(&target);
        releaser.join().unwrap();
        assert_eq!(outcome, Outcome::Restarted);
        let state = state.lock().unwrap();
        assert!(state.shutdowns >= 1);
        assert!(state.busy_refusals >= 1 || state.spawns == 1);
        assert!(!state.spawned_while_busy);
        assert_eq!(state.build_id, target);
    }

    #[test]
    fn two_watchers_serialize_and_only_build_once() {
        let repo = fake_repo();
        let home = tempfile::tempdir().unwrap();
        let old_build = source_fingerprint(repo.path()).unwrap();
        let state = fake_state(home.path(), &old_build);
        state.lock().unwrap().build_delay = Duration::from_millis(150);
        fs::write(
            repo.path().join("crates/host/src/lib.rs"),
            "// changed host\n",
        )
        .unwrap();
        let target = source_fingerprint(repo.path()).unwrap();
        let mut first = fake_supervisor(home.path(), repo.path(), Arc::clone(&state));
        let mut second = fake_supervisor(home.path(), repo.path(), Arc::clone(&state));
        let first_target = target.clone();
        let second_target = target.clone();
        let first_thread = thread::spawn(move || first.reconcile(&first_target));
        let second_thread = thread::spawn(move || second.reconcile(&second_target));
        let first_outcome = first_thread.join().unwrap();
        let second_outcome = second_thread.join().unwrap();
        assert!(first_outcome == Outcome::Restarted || second_outcome == Outcome::Restarted);
        assert_eq!(state.lock().unwrap().builds, 1);
        assert_eq!(state.lock().unwrap().spawns, 1);
        assert_eq!(state.lock().unwrap().build_id, target);
    }

    #[test]
    fn legacy_server_is_reported_and_built_once_without_being_stopped() {
        let repo = fake_repo();
        let home = tempfile::tempdir().unwrap();
        let old_build = source_fingerprint(repo.path()).unwrap();
        let state = fake_state(home.path(), &old_build);
        state.lock().unwrap().legacy = true;
        fs::write(
            repo.path().join("crates/server/src/lib.rs"),
            "// new method\n",
        )
        .unwrap();
        let target = source_fingerprint(repo.path()).unwrap();
        let mut supervisor = fake_supervisor(home.path(), repo.path(), Arc::clone(&state));
        assert_eq!(supervisor.reconcile(&target), Outcome::Migrated);
        assert_eq!(supervisor.reconcile(&target), Outcome::Migrated);
        {
            let state = state.lock().unwrap();
            assert_eq!(state.builds, 1);
            assert_eq!(state.shutdowns, 0);
            assert_eq!(state.spawns, 0);
            assert!(state.running);
        }
        fs::write(
            repo.path().join("crates/server/src/lib.rs"),
            "// newest method\n",
        )
        .unwrap();
        let newer = source_fingerprint(repo.path()).unwrap();
        assert_eq!(supervisor.reconcile(&newer), Outcome::Migrated);
        let state = state.lock().unwrap();
        assert_eq!(state.builds, 2);
        assert_eq!(state.shutdowns, 0);
        assert_eq!(state.spawns, 0);
    }

    #[test]
    fn parse_server_info_extracts_busy_and_identity() {
        let info = parse_server_info(&json!({
            "buildId": "abc",
            "pid": 12,
            "busy": true,
            "busyReason": "shell command running",
            "stopping": false,
            "shutdownRequested": false
        }))
        .unwrap();
        assert_eq!(info.build_id, "abc");
        assert!(info.busy);
        assert_eq!(info.busy_reason.as_deref(), Some("shell command running"));
        assert!(!info.stopping);
        assert!(!info.shutdown_requested);
        assert!(parse_server_info(&json!({})).is_err());
        assert!(is_unavailable("Connection refused (os error 111)"));
        assert!(!is_unavailable("unknown method: server_info"));
    }

    #[test]
    #[ignore = "smoke: builds dot-code with cargo and restarts a real server"]
    fn real_supervisor_smoke_builds_and_restarts_server_preserving_data() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Child, Command, Stdio};

        struct Guard(Option<Child>);
        impl Drop for Guard {
            fn drop(&mut self) {
                if let Some(child) = &mut self.0 {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }

        let repo_root = compile_time_repo_root().expect("repo root");
        let target = source_fingerprint(&repo_root).unwrap();
        let home = tempfile::tempdir().unwrap();
        let builder = CargoBuilder {
            repo_root: repo_root.clone(),
        };
        let current = builder.build().expect("cargo build");
        let bytes = fs::read(&current).unwrap();
        let needle = target.as_bytes();
        assert!(
            bytes.windows(needle.len()).any(|window| window == needle),
            "server binary does not embed its build id"
        );
        let replacement = vec![b'a'; needle.len()];
        let mut patched = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index..].starts_with(needle) {
                patched.extend_from_slice(&replacement);
                index += needle.len();
            } else {
                patched.push(bytes[index]);
                index += 1;
            }
        }
        let old_binary = home.path().join("old-dot-code");
        fs::write(&old_binary, patched).unwrap();
        fs::set_permissions(&old_binary, fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = os_env();
        env.insert(
            "DOT_CODE_HOME".to_string(),
            home.path().to_string_lossy().to_string(),
        );
        let child = Command::new(&old_binary)
            .args(["serve", "--idle-ms", "600000"])
            .envs(&env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut guard = Guard(Some(child));
        let client = Client::new(home.path().to_path_buf(), "smoke");
        let deadline = Instant::now() + Duration::from_secs(5);
        let old_info = loop {
            match client.call_existing("server_info", json!([])) {
                Ok(value) => break parse_server_info(&value).unwrap(),
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                Err(error) => panic!("old server did not start: {error}"),
            }
        };
        assert_eq!(old_info.build_id, "a".repeat(64));
        assert_ne!(old_info.build_id, target);
        client
            .call_existing("set_draft", json!(["session:smoke", "keep me", "[]", 1]))
            .unwrap();
        client
            .call_existing("set_ui_preference", json!(["dotcode.smoke", "kept"]))
            .unwrap();
        let mut supervisor = Supervisor::real(home.path().to_path_buf(), repo_root);
        assert_eq!(supervisor.reconcile(&target), Outcome::Restarted);
        if let Some(mut child) = guard.0.take() {
            child.wait().unwrap();
        }
        let info = client.call("server_info", json!([])).unwrap();
        let info = parse_server_info(&info).unwrap();
        assert_eq!(info.build_id, target);
        assert_ne!(info.build_id, old_info.build_id);
        assert!(client.call("load_models", json!([""])).is_ok());
        let drafts: Value = serde_json::from_str(
            client
                .call("get_drafts", json!([]))
                .unwrap()
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(drafts["session:smoke"]["text"], "keep me");
        let prefs: Value = serde_json::from_str(
            client
                .call("get_ui_preferences", json!([]))
                .unwrap()
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(prefs["dotcode.smoke"], "kept");
        assert_eq!(
            serde_json::from_str::<Value>(&fs::read_to_string(build_file(home.path())).unwrap())
                .unwrap()["buildId"],
            target
        );
        client.call_existing("shutdown_if_idle", json!([])).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while socket_path(home.path()).exists() {
            assert!(Instant::now() < deadline, "restarted server did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn os_env() -> std::collections::HashMap<String, String> {
        env::vars().collect()
    }
}
