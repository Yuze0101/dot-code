//! Dependency-direction and UI/core decoupling guards.
//!
//! These tests scan source files (comments and `#[cfg(test)] mod` blocks
//! stripped) so a misplaced import or direct filesystem/session write fails
//! locally and in CI, without needing to build every frontend.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Remove `//` comments outside string literals so documentation/comments do
/// not create false positives.
fn strip_line_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0;
    while index < bytes.len() {
        let ch = bytes[index] as char;
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '/' && bytes.get(index + 1) == Some(&b'/') {
            return line[..index].to_string();
        }
        index += 1;
    }
    line.to_string()
}

/// Production source only: strip comments and the first `#[cfg(test)] mod ...`
/// block (test modules live at the bottom of these files).
fn production_source(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    let code = text
        .lines()
        .map(strip_line_comment)
        .collect::<Vec<_>>()
        .join("\n");
    let marker = "#[cfg(test)]\nmod ";
    match code.find(marker) {
        Some(index) => code[..index].to_string(),
        None => code,
    }
}

fn source_dir(rel: &str) -> Vec<(String, String)> {
    let dir = root().join(rel);
    let mut files = Vec::new();
    if dir.is_file() {
        files.push(dir);
    } else {
        collect_rs(&dir, &mut files);
    }
    files
        .into_iter()
        .map(|path| {
            let label = path
                .strip_prefix(root())
                .unwrap_or(&path)
                .display()
                .to_string();
            (label, production_source(&path))
        })
        .collect()
}

fn assert_no_needles(files: &[(String, String)], needles: &[&str], reason: &str) {
    for (label, source) in files {
        for needle in needles {
            if source.contains(needle) {
                let line = source
                    .lines()
                    .position(|line| line.contains(needle))
                    .map(|index| index + 1)
                    .unwrap_or(0);
                panic!("{reason}: {label}:{line} contains forbidden `{needle}`");
            }
        }
    }
}

const TERMINAL_LIBS: &[&str] = &[
    "ratatui::",
    "use ratatui",
    "crossterm::",
    "use crossterm",
    "ratatui_image",
    "tui_markdown",
    "syntect::",
    "use syntect",
    "crate::tui",
];

#[test]
fn engine_and_application_layers_never_depend_on_frontends_or_terminal_libs() {
    let mut dirs = vec![
        "src/core",
        "src/host",
        "src/peering",
        "src/app",
        "src/model",
        "src/runtime",
    ];
    dirs.push("src/present.rs");
    for dir in dirs {
        let files = source_dir(dir);
        assert!(!files.is_empty(), "no source files found for {dir}");
        assert_no_needles(
            &files,
            TERMINAL_LIBS,
            "engine/application/view layers must stay frontend-free",
        );
    }
}

#[test]
fn engine_layers_do_not_depend_on_app_view_present_or_tui() {
    for dir in ["src/core", "src/host", "src/peering"] {
        let files = source_dir(dir);
        assert_no_needles(
            &files,
            &["crate::app", "crate::model", "crate::present", "crate::tui"],
            "core/host/peering must not depend on application/view/frontend layers",
        );
    }
}

#[test]
fn app_layer_has_no_view_models_or_terminal_code() {
    let files = source_dir("src/app");
    assert_no_needles(
        &files,
        &["crate::model", "crate::present", "crate::tui"],
        "app services must not depend on view models, presentation helpers or TUI",
    );
}

#[test]
fn runtime_layer_has_no_view_models_or_frontends() {
    let files = source_dir("src/runtime");
    assert_no_needles(
        &files,
        &["crate::model", "crate::app", "crate::tui"],
        "runtime must stay free of view models, app services and TUI",
    );
}

#[test]
fn model_layer_is_pure_view_data_without_io_or_host_dependency() {
    let files = source_dir("src/model");
    assert_no_needles(
        &files,
        &[
            "std::fs",
            "crate::host",
            "crate::runtime",
            "crate::tui",
            "write_atomic",
        ],
        "model reconstruction must be pure; disk IO belongs in app",
    );
}

#[test]
fn present_module_is_pure_formatting() {
    let files = source_dir("src/present.rs");
    assert_no_needles(
        &files,
        &[
            "std::fs",
            "crate::host",
            "crate::app",
            "crate::model",
            "crate::tui",
        ],
        "presentation helpers must stay pure and frontend-agnostic",
    );
}

#[test]
fn core_metrics_contains_data_aggregation_not_presentation_helpers() {
    let files = source_dir("src/core/metrics.rs");
    assert_no_needles(
        &files,
        &[
            "format_duration",
            "progress_bar",
            "sparkline",
            "category_bar",
            "format_visual_summary",
            "format_summary",
            "braille_cell",
        ],
        "display formatting belongs in src/present.rs, not core/metrics",
    );
}

#[test]
fn tui_production_code_goes_through_app_services_for_business_operations() {
    let files: Vec<(String, String)> = [
        "src/tui/state/mod.rs",
        "src/tui/state/adapter.rs",
        "src/tui/commands.rs",
        "src/tui/mod.rs",
    ]
    .into_iter()
    .map(|rel| (rel.to_string(), production_source(&root().join(rel))))
    .collect();
    assert_no_needles(
        &files,
        &[
            "Session::create",
            "Session::open",
            "Session::remove",
            "Session::list",
            "crate::host::Session",
            "Config::save",
            "Config::load",
            ".session.set_model(",
            ".session.set_reasoning_effort(",
            ".session.set_tool(",
            ".session.set_archived(",
            ".session.set_title(",
            ".session.set_context_window_override(",
            ".store.load(",
            ".store.save(",
            ".store.restore_last_good(",
            ".store.clear_pending(",
            ".session.runtime(",
            ".session.open_peer(",
            "std::fs::",
        ],
        "TUI production code must call app services instead of session/config/disk directly",
    );
}

#[test]
fn cli_and_acp_adapters_go_through_app_services() {
    let files: Vec<(String, String)> = ["src/cli/mod.rs", "src/acp.rs"]
        .into_iter()
        .map(|rel| (rel.to_string(), production_source(&root().join(rel))))
        .collect();
    assert_no_needles(
        &files,
        &[
            "Session::create",
            "Session::open",
            "Session::list",
            "Session::remove",
            "Session::set_archived",
            "Config::save",
            ".session.set_model(",
            ".session.set_reasoning_effort(",
            ".session.set_tool(",
            ".session.set_archived(",
            ".session.set_title(",
            ".session.set_identity(",
            ".session.set_context_window_override(",
            ".session.runtime(",
            ".session.open_peer(",
            ".store.load(",
            ".store.save(",
            ".store.restore_last_good(",
            ".store.clear_pending(",
            "std::fs::",
        ],
        "ACP/CLI adapters must call app session/stats services instead of session/config/disk directly",
    );
}

#[test]
fn tui_never_spawns_turn_threads_or_owns_handles_directly() {
    let files = source_dir("src/tui");
    assert_no_needles(
        &files,
        &["spawn_turn(", "TurnTask {", "runtime::TurnTask"],
        "TUI must drive SessionController instead of spawning turn threads",
    );
}

#[test]
fn app_controller_is_the_only_turn_spawn_site_in_app() {
    for (label, source) in source_dir("src/app") {
        if label.ends_with("src/app/controller.rs") {
            assert!(
                source.contains("runtime::spawn_turn("),
                "app controller should own turn spawning"
            );
        } else {
            assert!(
                !source.contains("spawn_turn("),
                "{label} must not spawn turns outside the session controller"
            );
        }
    }
}

#[test]
fn server_foundation_is_transport_agnostic() {
    let files: Vec<(String, String)> = [
        "src/app/protocol.rs",
        "src/app/bus.rs",
        "src/app/host.rs",
        "src/app/controller.rs",
    ]
    .into_iter()
    .map(|rel| (rel.to_string(), production_source(&root().join(rel))))
    .collect();
    assert_no_needles(
        &files,
        &[
            "tokio::",
            "std::net",
            "TcpListener",
            "UnixListener",
            "ratatui",
            "crossterm",
            "crate::tui",
            "crate::model",
        ],
        "protocol/bus/host/controller must stay frontend- and transport-agnostic",
    );
}

#[test]
fn server_transport_stays_above_engine_and_app_layers() {
    let files = source_dir("src/server");
    assert!(!files.is_empty(), "no source files found for src/server");
    assert_no_needles(
        &files,
        &[
            "crate::tui",
            "crate::model",
            "crate::present",
            "ratatui",
            "crossterm",
        ],
        "server transport must not depend on frontends or view models",
    );
    for dir in ["src/core", "src/host", "src/peering", "src/app"] {
        assert_no_needles(
            &source_dir(dir),
            &["crate::server"],
            "engine/app layers must not depend on the server transport",
        );
    }
}
