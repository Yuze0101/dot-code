//! Synchronous host helpers. No JavaScript value is implicitly coerced to a
//! command or a path. In particular, don't serialize arbitrary objects to JSON.
use crate::protocol::{JobLifetime, worker};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    io::{self, Write},
};
use v8::{FunctionCallbackArguments, Local, PinScope, Value};

use worker::{OUTPUT_LIMIT, TEXT_LIMIT};
pub struct Io {
    pub out: File,
    pub env: Vec<(String, String)>,
    pub written: usize,
}

impl Write for Io {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > OUTPUT_LIMIT - self.written {
            return Err(io::Error::other("Cell output exceeds 4 MiB"));
        }
        let n = self.out.write(buf)?;
        self.written += n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

fn text(scope: &PinScope, value: Local<Value>) -> Result<String> {
    let s = Local::<v8::String>::try_from(value).context("Expected a string")?;
    ensure!(s.utf8_length(scope) <= TEXT_LIMIT, "String exceeds 16 MiB");
    if s.is_onebyte() {
        return Ok(s.to_rust_string_lossy(scope));
    }
    // Never silently replace an unpaired JS surrogate in a file or argument.
    let mut units = vec![0; s.length()];
    s.write_v2(scope, 0, &mut units, v8::WriteFlags::empty());
    String::from_utf16(&units).context("Expected valid Unicode (unpaired surrogate)")
}
fn integer(value: Local<Value>) -> Result<u64> {
    let n = Local::<v8::Number>::try_from(value)
        .context("Expected a number")?
        .value();
    ensure!(
        n.fract() == 0. && (0.0..=9_007_199_254_740_991.).contains(&n),
        "Expected a non-negative safe integer"
    );
    Ok(n as u64)
}
fn string<'s>(scope: &PinScope<'s, '_>, text: &str) -> Result<Local<'s, Value>> {
    Ok(v8::String::new(scope, text)
        .context("String too large")?
        .into())
}
fn output<'s>(
    scope: &PinScope<'s, '_>,
    code: i32,
    fields: &[(&str, &str)],
) -> Result<Local<'s, Value>> {
    let object = v8::Object::new(scope);
    let put = |name: &str, value| -> Result<()> {
        let key = v8::String::new(scope, name).context("Missing output field")?;
        ensure!(
            object.create_data_property(scope, key.into(), value) == Some(true),
            "Cannot create output field"
        );
        Ok(())
    };
    put("code", v8::Integer::new(scope, code).into())?;
    for (name, value) in fields {
        put(name, string(scope, value)?)?;
    }
    Ok(object.into())
}

fn put_field<'s>(
    scope: &mut PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    value: Local<'s, Value>,
) -> Result<()> {
    let key = v8::String::new(scope, name).context("Missing job field")?;
    ensure!(
        object.create_data_property(scope, key.into(), value) == Some(true),
        "Cannot create job field"
    );
    Ok(())
}

fn strings(scope: &mut PinScope, value: Local<Value>, bytes: &mut usize) -> Result<Vec<String>> {
    let argv = Local::<v8::Array>::try_from(value).context("Expected an array of strings")?;
    let len = argv.length();
    ensure!(len <= 16384, "Too many arguments");
    let mut values = Vec::new();
    for i in 0..len {
        let value = argv.get_index(scope, i).context("Missing argument")?;
        let arg = text(scope, value)?;
        // Count empty arguments too so arrays cannot bypass the budget.
        *bytes += arg.len() + size_of::<String>();
        ensure!(*bytes <= TEXT_LIMIT, "Arguments exceed 16 MiB");
        values.push(arg);
    }
    Ok(values)
}

fn invoke<'s>(
    scope: &mut PinScope<'s, '_>,
    args: FunctionCallbackArguments,
) -> Result<Local<'s, Value>> {
    let op = text(scope, args.get(0))?;
    match op.as_str() {
        "print" => {
            let value = text(scope, args.get(1))?;
            let io = scope.get_slot_mut::<Io>().context("Outside a cell")?;
            writeln!(io, "{value}")?;
        }
        "read" => {
            let path = text(scope, args.get(1))?;
            let result = worker::read_text(&path)?;
            return string(scope, &result);
        }
        "write" => fs::write(text(scope, args.get(1))?, text(scope, args.get(2))?)?,
        "count_matches" | "replace_once" => {
            let source = text(scope, args.get(1))?;
            let pattern = text(scope, args.get(2))?;
            if op == "count_matches" {
                return Ok(v8::Number::new(
                    scope,
                    worker::count_matches(&source, &pattern)? as f64,
                )
                .into());
            }
            let replacement = text(scope, args.get(3))?;
            return string(
                scope,
                &worker::replace_once(&source, &pattern, &replacement)?,
            );
        }
        "read_lines" => {
            let path = text(scope, args.get(1))?;
            let start = integer(args.get(2))?.try_into()?;
            let count = integer(args.get(3))?.try_into()?;
            return string(scope, &worker::read_lines(&path, start, count)?);
        }
        "read_many" => {
            let paths = strings(scope, args.get(1), &mut 0)?;
            let io = scope.get_slot_mut::<Io>().context("Outside a cell")?;
            worker::read_many(&paths, io)?;
        }
        "parallel" | "parallel_capture" => {
            let list = Local::<v8::Array>::try_from(args.get(1))
                .context("Expected an array of commands")?;
            let n = list.length();
            // The shared scheduler runs waves of eight, just like Starlark.
            ensure!(n <= 16384, "Too many commands");
            let mut bytes = 0;
            let mut commands = Vec::new();
            for i in 0..n {
                let row = list.get_index(scope, i).context("Missing command")?;
                commands.push(strings(scope, row, &mut bytes)?);
            }
            let io = scope.get_slot_mut::<Io>().context("Outside a cell")?;
            if op == "parallel" {
                worker::parallel(commands, &io.env.clone(), io)?;
            } else {
                let results = worker::parallel_capture(commands, &io.env)?;
                let mut rows = Vec::new();
                for (code, combined) in results {
                    let fields = [
                        v8::Integer::new(scope, code).into(),
                        string(scope, &combined)?,
                    ];
                    rows.push(v8::Array::new_with_elements(scope, &fields).into());
                }
                return Ok(v8::Array::new_with_elements(scope, &rows).into());
            }
        }
        "web_fetch" => {
            let io = scope.get_slot::<Io>().context("Outside a cell")?;
            let exe = std::env::var("DOT_CODE_EXE").context("Missing Dot Code path")?;
            let url = text(scope, args.get(1))?;
            let refresh = integer(args.get(2))? != 0;
            let mut command = vec!["web".to_string(), "fetch".to_string(), "--json".to_string()];
            if refresh {
                command.push("--refresh".to_string());
            }
            command.push(url);
            let (code, stdout, stderr) = worker::run(&exe, command, &io.env)?;
            if code != 0 {
                let message = stderr.trim();
                let message = message.strip_prefix("dot-code: ").unwrap_or(message);
                if !message.is_empty() {
                    bail!("{message}");
                }
                bail!("web helper failed with exit status {code}");
            }
            ensure!(!stdout.trim().is_empty(), "web helper returned no output");
            return string(scope, stdout.trim_end());
        }
        "run" | "spawn" => {
            let program = text(scope, args.get(1))?;
            let values = strings(scope, args.get(2), &mut program.len())?;
            if op == "run" {
                let io = scope.get_slot::<Io>().context("Outside a cell")?;
                let (code, stdout, stderr) = worker::run(&program, values, &io.env)?;
                return output(scope, code, &[("stdout", &stdout), ("stderr", &stderr)]);
            }
            let timeout_s = integer(args.get(3))?;
            let lifetime = if args.get(4).is_undefined() {
                JobLifetime::Turn
            } else {
                match text(scope, args.get(4))?.as_str() {
                    "turn" | "" => JobLifetime::Turn,
                    "session" => JobLifetime::Session,
                    other => bail!("Unknown job lifetime {other}; use \"turn\" or \"session\""),
                }
            };
            let id = worker::jobs().spawn_with_lifetime(&program, values, timeout_s, lifetime)?;
            return Ok(v8::Number::new(scope, id as f64).into());
        }
        "poll" => {
            let done = worker::jobs().poll(integer(args.get(1))?)?;
            return Ok(v8::Boolean::new(scope, done).into());
        }
        "wait" => {
            let id = integer(args.get(1))?;
            if args.get(2).is_undefined() {
                let (code, combined) = worker::jobs().wait(id)?;
                return output(scope, code, &[("output", &combined)]);
            }
            let timeout_ms = integer(args.get(2))?;
            match worker::jobs().wait_timeout(id, timeout_ms)? {
                Some((code, combined)) => return output(scope, code, &[("output", &combined)]),
                None => {
                    let object = v8::Object::new(scope);
                    let key = v8::String::new(scope, "pending").context("Missing pending field")?;
                    ensure!(
                        object.create_data_property(
                            scope,
                            key.into(),
                            v8::Boolean::new(scope, true).into()
                        ) == Some(true),
                        "Cannot create pending field"
                    );
                    return Ok(object.into());
                }
            }
        }
        "cancel" => worker::jobs().cancel(integer(args.get(1))?)?,
        "jobs" => {
            let jobs = worker::jobs().list()?;
            let mut rows = Vec::new();
            for info in jobs {
                let object = v8::Object::new(scope);
                put_field(
                    scope,
                    object,
                    "id",
                    v8::Number::new(scope, info.id as f64).into(),
                )?;
                put_field(scope, object, "command", string(scope, &info.command)?)?;
                put_field(scope, object, "state", string(scope, &info.state)?)?;
                put_field(
                    scope,
                    object,
                    "lifetime",
                    string(scope, info.lifetime.as_str())?,
                )?;
                put_field(
                    scope,
                    object,
                    "elapsed_s",
                    v8::Number::new(scope, info.elapsed_s as f64).into(),
                )?;
                let exit_code = match info.exit_code {
                    Some(code) => v8::Integer::new(scope, code).into(),
                    None => v8::null(scope).into(),
                };
                put_field(scope, object, "exit_code", exit_code)?;
                put_field(scope, object, "output", string(scope, &info.output)?)?;
                rows.push(object.into());
            }
            return Ok(v8::Array::new_with_elements(scope, &rows).into());
        }
        "tail" => {
            let id = integer(args.get(1))?;
            let lines = if args.get(2).is_undefined() {
                None
            } else {
                Some(integer(args.get(2))?)
            };
            let (text, truncated) = worker::jobs().tail(id, lines)?;
            let text = if truncated {
                format!("{text}\n[truncated; full output is in the job output file]")
            } else {
                text
            };
            return string(scope, &text);
        }
        _ => bail!("Unknown helper"),
    }
    Ok(v8::undefined(scope).into())
}

pub fn native(scope: &mut PinScope, args: FunctionCallbackArguments, mut rv: v8::ReturnValue) {
    // Reading argument arrays may invoke a JS getter. Preserve the thrown
    // value (including its identity) rather than synthesizing a Rust error.
    let message = {
        v8::tc_scope!(let tc, scope);
        match invoke(tc, args) {
            Ok(value) => {
                rv.set(value);
                return;
            }
            Err(_) if tc.has_caught() => {
                tc.rethrow();
                return;
            }
            Err(err) => format!("{err:#}"),
        }
    };
    if let Some(msg) = v8::String::new(scope, &message[..message.floor_char_boundary(4096)]) {
        let e = v8::Exception::error(scope, msg);
        scope.throw_exception(e);
    }
}
