use serde::Serialize;
use std::path::PathBuf;

#[cfg(any(target_os = "macos", target_os = "linux"))]
const MAX_TERMINALS: usize = 12;
pub const PLATFORM_ERROR: &str = "Integrated terminals currently require macOS or Linux.";
#[cfg(any(target_os = "macos", target_os = "linux"))]
const RING_CAPACITY: usize = 1_000_000;

pub fn supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "linux"))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExitInfo {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalListItem {
    pub id: String,
    pub session_id: String,
    pub name: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    pub started: u64,
    pub running: bool,
    pub exit: Option<ExitInfo>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalRead {
    pub id: String,
    pub session_id: String,
    pub name: String,
    pub cwd: String,
    pub cols: u32,
    pub rows: u32,
    pub started: u64,
    pub output: String,
    pub cursor: u64,
    pub reset: bool,
    pub exit: Option<ExitInfo>,
    pub running: bool,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod imp {
    use super::{ExitInfo, MAX_TERMINALS, PathBuf, RING_CAPACITY, TerminalListItem, TerminalRead};
    use nix::libc;
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::pty::{Winsize, openpty};
    use nix::sys::signal::{Signal, killpg};
    use nix::unistd::Pid;
    use std::fs::File;
    use std::io::{ErrorKind, Read, Write};
    use std::os::fd::{AsRawFd, BorrowedFd};
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::path::Path;
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn now_millis() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0)
    }

    pub struct TerminalRegistry {
        next_id: u64,
        terminals: Vec<Terminal>,
    }

    struct Terminal {
        id: String,
        session_id: String,
        name: String,
        cwd: String,
        started: u64,
        master: Arc<Mutex<File>>,
        shared: Arc<Mutex<TerminalBuffer>>,
        pid: i32,
    }

    struct TerminalBuffer {
        output: String,
        base_offset: u64,
        running: bool,
        exit: Option<ExitInfo>,
        cols: u32,
        rows: u32,
    }

    #[derive(Default)]
    struct Utf8Decoder {
        pending: Vec<u8>,
    }

    impl Utf8Decoder {
        fn push(&mut self, bytes: &[u8]) -> String {
            let mut buffer = std::mem::take(&mut self.pending);
            buffer.extend_from_slice(bytes);
            let mut output = String::new();
            let mut pos = 0;
            while pos < buffer.len() {
                match std::str::from_utf8(&buffer[pos..]) {
                    Ok(text) => {
                        output.push_str(text);
                        pos = buffer.len();
                    }
                    Err(error) => {
                        let valid = error.valid_up_to();
                        if valid > 0 {
                            // SAFETY: `valid_up_to` is guaranteed to be a UTF-8 boundary.
                            output.push_str(unsafe {
                                std::str::from_utf8_unchecked(&buffer[pos..pos + valid])
                            });
                            pos += valid;
                        }
                        match error.error_len() {
                            Some(invalid) => {
                                output.push('\u{FFFD}');
                                pos += invalid;
                            }
                            None => {
                                self.pending = buffer[pos..].to_vec();
                                return output;
                            }
                        }
                    }
                }
            }
            output
        }
    }

    fn clamp_size(cols: u32, rows: u32) -> (u32, u32) {
        let cols = if cols == 0 { 100 } else { cols.clamp(10, 500) };
        let rows = if rows == 0 { 30 } else { rows.clamp(2, 200) };
        (cols, rows)
    }

    fn set_cloexec(fd: i32) -> Result<(), String> {
        // SAFETY: `fd` is an open descriptor owned by the caller.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags < 0 {
            return Err(format!(
                "Failed to configure terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `fd` is an open descriptor owned by the caller.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
            return Err(format!(
                "Failed to configure terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    fn set_nonblocking(fd: i32) -> Result<(), String> {
        // SAFETY: `fd` is an open descriptor owned by the caller.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 {
            return Err(format!(
                "Failed to configure terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: `fd` is an open descriptor owned by the caller.
        if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(format!(
                "Failed to configure terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    fn shell_path() -> String {
        std::env::var("SHELL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && Path::new(value).is_file())
            .unwrap_or_else(|| "/bin/bash".to_string())
    }

    fn append_output(shared: &Arc<Mutex<TerminalBuffer>>, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut state = lock(shared);
        state.output.push_str(text);
        let len = state.output.len();
        if len > RING_CAPACITY {
            let mut drop = len - RING_CAPACITY;
            while drop < len && !state.output.is_char_boundary(drop) {
                drop += 1;
            }
            state.output.drain(..drop);
            state.base_offset += drop as u64;
        }
    }

    fn read_available(
        master: &Arc<Mutex<File>>,
        shared: &Arc<Mutex<TerminalBuffer>>,
        decoder: &mut Utf8Decoder,
        buffer: &mut [u8],
    ) -> bool {
        for _ in 0..256 {
            let result = {
                let file = lock(master);
                let mut handle = &*file;
                handle.read(buffer)
            };
            match result {
                Ok(0) => return true,
                Ok(count) => {
                    let text = decoder.push(&buffer[..count]);
                    append_output(shared, &text);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return false,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return true,
            }
        }
        false
    }

    fn exit_info(status: ExitStatus) -> ExitInfo {
        ExitInfo {
            code: status.code(),
            signal: status.signal(),
        }
    }

    fn finish_terminal(shared: &Arc<Mutex<TerminalBuffer>>, status: ExitStatus) {
        let mut state = lock(shared);
        state.running = false;
        state.exit = Some(exit_info(status));
    }

    fn finish_unknown(shared: &Arc<Mutex<TerminalBuffer>>) {
        let mut state = lock(shared);
        state.running = false;
        state.exit = Some(ExitInfo {
            code: None,
            signal: None,
        });
    }

    fn reader_loop(master: Arc<Mutex<File>>, mut child: Child, shared: Arc<Mutex<TerminalBuffer>>) {
        let mut decoder = Utf8Decoder::default();
        let mut buffer = [0u8; 8192];
        let master_fd = {
            let file = lock(&master);
            file.as_raw_fd()
        };
        // SAFETY: `master` owns the descriptor for the whole duration of this loop.
        let borrowed = unsafe { BorrowedFd::borrow_raw(master_fd) };
        let mut eof = false;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let _ = read_available(&master, &shared, &mut decoder, &mut buffer);
                    finish_terminal(&shared, status);
                    return;
                }
                Ok(None) => {}
                Err(_) => {
                    let _ = read_available(&master, &shared, &mut decoder, &mut buffer);
                    finish_unknown(&shared);
                    return;
                }
            }
            if eof {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            let mut descriptors = [PollFd::new(borrowed, PollFlags::POLLIN)];
            match poll(&mut descriptors, PollTimeout::from(100u16)) {
                Ok(_) => {
                    let events = descriptors[0].revents().unwrap_or(PollFlags::empty());
                    if events.intersects(
                        PollFlags::POLLIN
                            | PollFlags::POLLHUP
                            | PollFlags::POLLERR
                            | PollFlags::POLLNVAL,
                    ) && read_available(&master, &shared, &mut decoder, &mut buffer)
                    {
                        eof = true;
                    }
                }
                Err(nix::errno::Errno::EINTR) => {}
                Err(_) => eof = true,
            }
        }
    }

    fn write_all(
        master: &Arc<Mutex<File>>,
        shared: &Arc<Mutex<TerminalBuffer>>,
        data: &[u8],
    ) -> Result<(), String> {
        {
            let state = lock(shared);
            if !state.running || state.exit.is_some() {
                return Err("Terminal has exited.".to_string());
            }
        }
        let file = lock(master);
        let mut written = 0;
        let deadline = Instant::now() + Duration::from_secs(2);
        while written < data.len() {
            let result = {
                let mut handle = &*file;
                handle.write(&data[written..])
            };
            match result {
                Ok(0) => return Err("Terminal input is blocked; try again.".to_string()),
                Ok(count) => written += count,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err("Terminal input is blocked; try again.".to_string());
                    }
                    let timeout = remaining
                        .min(Duration::from_millis(100))
                        .as_millis()
                        .clamp(1, u16::MAX as u128) as u16;
                    // SAFETY: `file` keeps the descriptor open for the duration of `poll`.
                    let mut descriptors = [PollFd::new(
                        unsafe { BorrowedFd::borrow_raw(file.as_raw_fd()) },
                        PollFlags::POLLOUT,
                    )];
                    match poll(&mut descriptors, PollTimeout::from(timeout)) {
                        Ok(_) => {}
                        Err(nix::errno::Errno::EINTR) => {}
                        Err(_) => return Err("Terminal is no longer available.".to_string()),
                    }
                }
                Err(_) => return Err("Terminal is no longer available.".to_string()),
            }
        }
        Ok(())
    }

    fn signal_group(pid: i32, signal: Signal) {
        let _ = killpg(Pid::from_raw(pid), signal);
    }

    fn terminate_terminal(pid: i32, shared: Arc<Mutex<TerminalBuffer>>) {
        if !lock(&shared).running {
            return;
        }
        signal_group(pid, Signal::SIGHUP);
        signal_group(pid, Signal::SIGTERM);
        let _ = thread::Builder::new()
            .name("dot-code-terminal-reaper".to_string())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if !lock(&shared).running {
                        return;
                    }
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    thread::sleep((deadline - now).min(Duration::from_millis(50)));
                }
                if lock(&shared).running {
                    signal_group(pid, Signal::SIGKILL);
                }
            });
    }

    fn read_terminal(terminal: &Terminal, after: u64) -> TerminalRead {
        let state = lock(&terminal.shared);
        let total = state.base_offset + state.output.len() as u64;
        let relative = after.checked_sub(state.base_offset);
        let (output, reset) = match relative {
            Some(offset)
                if after <= total
                    && (offset as usize) <= state.output.len()
                    && state.output.is_char_boundary(offset as usize) =>
            {
                (state.output[offset as usize..].to_string(), false)
            }
            _ => (state.output.clone(), true),
        };
        TerminalRead {
            id: terminal.id.clone(),
            session_id: terminal.session_id.clone(),
            name: terminal.name.clone(),
            cwd: terminal.cwd.clone(),
            cols: state.cols,
            rows: state.rows,
            started: terminal.started,
            output,
            cursor: total,
            reset,
            exit: state.exit.clone(),
            running: state.running,
        }
    }

    fn list_item(terminal: &Terminal) -> TerminalListItem {
        let state = lock(&terminal.shared);
        TerminalListItem {
            id: terminal.id.clone(),
            session_id: terminal.session_id.clone(),
            name: terminal.name.clone(),
            cwd: terminal.cwd.clone(),
            cols: state.cols,
            rows: state.rows,
            started: terminal.started,
            running: state.running,
            exit: state.exit.clone(),
        }
    }

    struct SpawnedTerminal {
        master: Arc<Mutex<File>>,
        shared: Arc<Mutex<TerminalBuffer>>,
        pid: i32,
    }

    fn spawn_shell(cwd: &Path, cols: u32, rows: u32) -> Result<SpawnedTerminal, String> {
        let winsize = Winsize {
            ws_row: rows as u16,
            ws_col: cols as u16,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pty = openpty(Some(&winsize), None)
            .map_err(|error| format!("Failed to create terminal: {error}"))?;
        let master_fd = pty.master.as_raw_fd();
        let slave_fd = pty.slave.as_raw_fd();
        set_nonblocking(master_fd)?;
        set_cloexec(master_fd)?;
        set_cloexec(slave_fd)?;

        let slave = File::from(pty.slave);
        let stdout = slave
            .try_clone()
            .map_err(|error| format!("Failed to configure terminal: {error}"))?;
        let stderr = slave
            .try_clone()
            .map_err(|error| format!("Failed to configure terminal: {error}"))?;
        set_cloexec(slave.as_raw_fd())?;
        set_cloexec(stdout.as_raw_fd())?;
        set_cloexec(stderr.as_raw_fd())?;

        let shell = shell_path();
        let mut command = Command::new(&shell);
        command.arg("-i");
        command.current_dir(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.stdin(Stdio::from(slave));
        command.stdout(Stdio::from(stdout));
        command.stderr(Stdio::from(stderr));
        let pre_fd = slave_fd;
        // SAFETY: the closure only invokes async-signal-safe libc calls.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let mut result = libc::ioctl(pre_fd, libc::TIOCSCTTY as libc::c_ulong, 0);
                if result < 0 {
                    result = libc::ioctl(0, libc::TIOCSCTTY as libc::c_ulong, 0);
                }
                if result < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command
            .spawn()
            .map_err(|error| format!("Failed to start terminal: {error}"))?;
        drop(command);

        let pid = child.id() as i32;
        let master = Arc::new(Mutex::new(File::from(pty.master)));
        let shared = Arc::new(Mutex::new(TerminalBuffer {
            output: String::new(),
            base_offset: 0,
            running: true,
            exit: None,
            cols,
            rows,
        }));

        let reader_master = Arc::clone(&master);
        let reader_shared = Arc::clone(&shared);
        if let Err(error) = thread::Builder::new()
            .name("dot-code-terminal".to_string())
            .spawn(move || reader_loop(reader_master, child, reader_shared))
        {
            let _ = child_kill(pid);
            return Err(format!("Failed to start terminal reader: {error}"));
        }
        Ok(SpawnedTerminal {
            master,
            shared,
            pid,
        })
    }

    fn child_kill(pid: i32) -> Result<(), nix::errno::Errno> {
        killpg(Pid::from_raw(pid), Signal::SIGKILL)
    }

    impl TerminalRegistry {
        pub fn new() -> Self {
            Self {
                next_id: 0,
                terminals: Vec::new(),
            }
        }

        pub fn count(&self) -> usize {
            self.terminals.len()
        }

        pub fn list(&self, session_id: &str) -> Vec<TerminalListItem> {
            self.terminals
                .iter()
                .filter(|terminal| terminal.session_id == session_id)
                .map(list_item)
                .collect()
        }

        pub fn start(
            &mut self,
            session_id: &str,
            cwd: PathBuf,
            cols: u32,
            rows: u32,
            command: Option<String>,
            name: Option<String>,
        ) -> Result<TerminalRead, String> {
            if self.terminals.len() >= MAX_TERMINALS {
                return Err("Too many integrated terminals are open.".to_string());
            }
            let command = match command {
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        None
                    } else if trimmed.chars().count() > 4000 {
                        return Err("Terminal command is too long.".to_string());
                    } else {
                        Some(trimmed.to_string())
                    }
                }
                None => None,
            };
            let name = name
                .unwrap_or_default()
                .trim()
                .chars()
                .take(60)
                .collect::<String>();
            let (cols, rows) = clamp_size(cols, rows);
            let SpawnedTerminal {
                master,
                shared,
                pid,
            } = spawn_shell(&cwd, cols, rows)?;

            if let Some(command) = command {
                let input = format!("{command}\r");
                if let Err(error) = write_all(&master, &shared, input.as_bytes()) {
                    terminate_terminal(pid, Arc::clone(&shared));
                    return Err(error);
                }
            }

            self.next_id = self.next_id.wrapping_add(1);
            let started = now_millis();
            let terminal = Terminal {
                id: format!("terminal-{}", self.next_id),
                session_id: session_id.to_string(),
                name,
                cwd: cwd.display().to_string(),
                started,
                master,
                shared,
                pid,
            };
            let snapshot = read_terminal(&terminal, 0);
            self.terminals.push(terminal);
            Ok(snapshot)
        }

        pub fn read(&self, session_id: &str, id: &str, after: u64) -> Result<TerminalRead, String> {
            let terminal = self
                .terminals
                .iter()
                .find(|terminal| terminal.session_id == session_id && terminal.id == id)
                .ok_or_else(|| "Terminal not found.".to_string())?;
            Ok(read_terminal(terminal, after))
        }

        pub fn write(&self, session_id: &str, id: &str, data: &str) -> Result<(), String> {
            if data.len() > 65536 {
                return Err("Terminal input exceeds 65536 bytes.".to_string());
            }
            let terminal = self
                .terminals
                .iter()
                .find(|terminal| terminal.session_id == session_id && terminal.id == id)
                .ok_or_else(|| "Terminal not found.".to_string())?;
            write_all(&terminal.master, &terminal.shared, data.as_bytes())
        }

        pub fn resize(&self, session_id: &str, id: &str, cols: u32, rows: u32) -> bool {
            let Some(terminal) = self
                .terminals
                .iter()
                .find(|terminal| terminal.session_id == session_id && terminal.id == id)
            else {
                return false;
            };
            let (cols, rows) = clamp_size(cols, rows);
            let winsize = libc::winsize {
                ws_row: rows as u16,
                ws_col: cols as u16,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            let master = lock(&terminal.master);
            // SAFETY: `master` owns the valid descriptor for the ioctl call.
            let result = unsafe {
                libc::ioctl(
                    master.as_raw_fd(),
                    libc::TIOCSWINSZ as libc::c_ulong,
                    &winsize as *const libc::winsize,
                )
            };
            if result != 0 {
                return false;
            }
            let mut state = lock(&terminal.shared);
            state.cols = cols;
            state.rows = rows;
            true
        }

        pub fn close(&mut self, session_id: &str, id: &str) -> bool {
            let Some(index) = self
                .terminals
                .iter()
                .position(|terminal| terminal.session_id == session_id && terminal.id == id)
            else {
                return false;
            };
            let terminal = self.terminals.remove(index);
            terminate_terminal(terminal.pid, Arc::clone(&terminal.shared));
            true
        }

        pub fn close_session(&mut self, session_id: &str) -> bool {
            let mut closed = false;
            let mut index = 0;
            while index < self.terminals.len() {
                if self.terminals[index].session_id == session_id {
                    let terminal = self.terminals.remove(index);
                    terminate_terminal(terminal.pid, Arc::clone(&terminal.shared));
                    closed = true;
                } else {
                    index += 1;
                }
            }
            closed
        }

        pub fn has_running(&self, session_id: &str) -> bool {
            self.terminals
                .iter()
                .any(|terminal| terminal.session_id == session_id && lock(&terminal.shared).running)
        }

        pub fn close_all(&mut self) -> bool {
            if self.terminals.is_empty() {
                return false;
            }
            for terminal in self.terminals.drain(..) {
                terminate_terminal(terminal.pid, Arc::clone(&terminal.shared));
            }
            true
        }
    }

    impl Default for TerminalRegistry {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Drop for TerminalRegistry {
        fn drop(&mut self) {
            self.close_all();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        fn temp_dir() -> tempfile::TempDir {
            tempfile::tempdir().unwrap()
        }

        fn wait_read<F>(
            registry: &TerminalRegistry,
            session_id: &str,
            id: &str,
            mut after: u64,
            mut output: String,
            mut condition: F,
        ) -> (TerminalRead, String)
        where
            F: FnMut(&TerminalRead, &str) -> bool,
        {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let item = registry.read(session_id, id, after).unwrap();
                if item.reset {
                    output.clear();
                }
                output.push_str(&item.output);
                after = item.cursor;
                if condition(&item, &output) {
                    return (item, output);
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for terminal output: {output:?}"
                );
                thread::sleep(Duration::from_millis(20));
            }
        }

        #[test]
        fn terminal_lifecycle_owner_isolation_and_io() {
            let work = temp_dir();
            let other_work = temp_dir();
            let mut registry = TerminalRegistry::new();
            let started = registry
                .start(
                    "session-a",
                    work.path().to_path_buf(),
                    0,
                    0,
                    Some("echo started".to_string()),
                    Some("  my terminal  ".to_string()),
                )
                .unwrap();
            assert_eq!(started.cols, 100);
            assert_eq!(started.rows, 30);
            assert_eq!(started.name, "my terminal");
            assert!(started.running);
            assert!(started.exit.is_none());
            assert_eq!(started.cwd, work.path().to_path_buf().display().to_string());
            assert_eq!(started.session_id, "session-a");
            let id = started.id.clone();

            let other = registry
                .start(
                    "session-b",
                    other_work.path().to_path_buf(),
                    80,
                    24,
                    None,
                    None,
                )
                .unwrap();
            assert_eq!(other.cols, 80);
            assert_eq!(other.rows, 24);

            let listed = registry.list("session-a");
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].id, id);
            assert_eq!(listed[0].session_id, "session-a");
            assert!(listed[0].running);
            assert!(listed[0].started > 0);
            assert_eq!(registry.list("session-b").len(), 1);
            assert!(registry.list("missing").is_empty());

            let (_, text) = wait_read(
                &registry,
                "session-a",
                &id,
                started.cursor,
                started.output.clone(),
                |_, text| text.contains("started"),
            );
            assert!(text.contains("started"));

            // Writes and delta reads.
            let written = registry.read("session-a", &id, 0).unwrap();
            registry.write("session-a", &id, "echo hello\r").unwrap();
            let (_, text) = wait_read(
                &registry,
                "session-a",
                &id,
                written.cursor,
                String::new(),
                |_, text| text.contains("hello"),
            );
            assert!(text.contains("hello"));

            // Owner isolation: another session may not touch this terminal.
            assert!(registry.read("session-b", &id, 0).is_err());
            assert!(registry.write("session-b", &id, "nope").is_err());
            assert!(!registry.resize("session-b", &id, 60, 20));
            assert!(!registry.close("session-b", &id));
            assert!(registry.read("session-a", "terminal-missing", 0).is_err());

            // Oversized input and overlong commands.
            assert!(
                registry
                    .write("session-a", &id, &"x".repeat(65537))
                    .is_err()
            );
            assert!(
                registry
                    .start(
                        "session-a",
                        work.path().to_path_buf(),
                        80,
                        24,
                        Some("y".repeat(4001)),
                        None,
                    )
                    .is_err()
            );

            // Resize updates stored dimensions.
            assert!(registry.resize("session-a", &id, 999, 1));
            let resized = registry.read("session-a", &id, 0).unwrap();
            assert_eq!(resized.cols, 500);
            assert_eq!(resized.rows, 2);
            assert!(registry.resize("session-a", &id, 120, 40));
            let resized = registry.read("session-a", &id, 0).unwrap();
            assert_eq!(resized.cols, 120);
            assert_eq!(resized.rows, 40);

            assert!(registry.close("session-a", &id));
            assert!(!registry.close("session-a", &id));
            assert!(registry.list("session-a").is_empty());
            assert_eq!(registry.list("session-b").len(), 1);
            assert!(registry.close_session("session-b"));
            assert!(!registry.close_session("session-b"));
            assert!(registry.list("session-b").is_empty());
        }

        #[test]
        fn terminal_reports_exit_status_and_rejects_input() {
            let work = temp_dir();
            let mut registry = TerminalRegistry::new();
            let started = registry
                .start(
                    "session-exit",
                    work.path().to_path_buf(),
                    80,
                    24,
                    Some("exit 7".to_string()),
                    None,
                )
                .unwrap();
            let id = started.id.clone();

            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let item = registry.read("session-exit", &id, 0).unwrap();
                if !item.running {
                    assert_eq!(
                        item.exit,
                        Some(ExitInfo {
                            code: Some(7),
                            signal: None
                        })
                    );
                    break;
                }
                assert!(Instant::now() < deadline, "terminal did not exit");
                thread::sleep(Duration::from_millis(20));
            }
            let listed = registry.list("session-exit");
            assert_eq!(listed.len(), 1);
            assert!(!listed[0].running);
            assert_eq!(listed[0].exit.as_ref().and_then(|exit| exit.code), Some(7));
            assert!(registry.write("session-exit", &id, "echo nope\r").is_err());
            assert!(registry.close("session-exit", &id));
            assert!(registry.list("session-exit").is_empty());
        }

        #[test]
        fn utf8_decoder_and_ring_trim_keep_character_boundaries() {
            let mut decoder = Utf8Decoder::default();
            let bytes = "héllo ".as_bytes();
            let split = 2;
            let mut text = decoder.push(&bytes[..split]);
            text.push_str(&decoder.push(&bytes[split..]));
            assert_eq!(text, "héllo ");

            let mut decoder = Utf8Decoder::default();
            let bytes = "a\u{1F600}b".as_bytes();
            let cut = 2;
            assert_eq!(decoder.push(&bytes[..cut]), "a");
            assert_eq!(decoder.push(&bytes[cut..]), "\u{1F600}b");

            let shared = Arc::new(Mutex::new(TerminalBuffer {
                output: String::new(),
                base_offset: 0,
                running: true,
                exit: None,
                cols: 80,
                rows: 24,
            }));
            let chunk = "é".repeat(300_000);
            append_output(&shared, &chunk);
            append_output(&shared, &chunk);
            let state = lock(&shared);
            assert!(state.output.len() <= RING_CAPACITY);
            assert!(state.base_offset > 0);
            assert!(state.output.is_char_boundary(0));
            assert_eq!(
                state.base_offset + state.output.len() as u64,
                (chunk.len() * 2) as u64
            );
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
mod imp {
    use super::{PLATFORM_ERROR, PathBuf, TerminalListItem, TerminalRead};

    pub struct TerminalRegistry;

    impl TerminalRegistry {
        pub fn new() -> Self {
            Self
        }

        pub fn count(&self) -> usize {
            0
        }

        pub fn list(&self, _session_id: &str) -> Vec<TerminalListItem> {
            Vec::new()
        }

        pub fn start(
            &mut self,
            _session_id: &str,
            _cwd: PathBuf,
            _cols: u32,
            _rows: u32,
            _command: Option<String>,
            _name: Option<String>,
        ) -> Result<TerminalRead, String> {
            Err(PLATFORM_ERROR.to_string())
        }

        pub fn read(
            &self,
            _session_id: &str,
            _id: &str,
            _after: u64,
        ) -> Result<TerminalRead, String> {
            Err(PLATFORM_ERROR.to_string())
        }

        pub fn write(&self, _session_id: &str, _id: &str, _data: &str) -> Result<(), String> {
            Err(PLATFORM_ERROR.to_string())
        }

        pub fn resize(&self, _session_id: &str, _id: &str, _cols: u32, _rows: u32) -> bool {
            false
        }

        pub fn close(&mut self, _session_id: &str, _id: &str) -> bool {
            false
        }

        pub fn close_session(&mut self, _session_id: &str) -> bool {
            false
        }

        pub fn has_running(&self, _session_id: &str) -> bool {
            false
        }

        pub fn close_all(&mut self) -> bool {
            false
        }
    }

    impl Default for TerminalRegistry {
        fn default() -> Self {
            Self::new()
        }
    }
}

pub use imp::TerminalRegistry;
