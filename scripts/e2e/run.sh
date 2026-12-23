#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
E2E_ROOT="/tmp/dot-code-ui-e2e"
PROJECT="$E2E_ROOT/project"
HOME_DIR="$E2E_ROOT/home"
CAPTURE_DIR="$E2E_ROOT/captures"
SERVER_SCRIPT="$ROOT/scripts/e2e/fake_server.py"
TEST_FILE="crates/ui/.e2e/Acceptance.test.tsx"
OUT_DIR=""
SERVER_PID=""
CURRENT_STAGE="setup"

usage() {
  printf '%s\n' \
    "Usage: scripts/e2e/run.sh [--captures <dir>]" \
    "" \
    "Runs the Dot Code desktop and TUI acceptance flows against a local fake model server" \
    "and an isolated DOT_CODE_HOME under $E2E_ROOT." \
    "The temporary project, fake server, isolated host data, and screenshots are removed on exit." \
    "Pass --captures <dir> to copy the desktop PNG and TUI cell JSON captures to <dir>."
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --captures)
      if [[ $# -lt 2 ]]; then
        echo "error: --captures requires a directory" >&2
        exit 2
      fi
      OUT_DIR="$2"
      shift 2
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -n "$OUT_DIR" ]]; then
  case "$OUT_DIR" in
    /*) ;;
    *) OUT_DIR="$PWD/$OUT_DIR" ;;
  esac
fi

cleanup() {
  status=$?
  trap - EXIT INT TERM
  if [[ -n "$SERVER_PID" ]]; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
    SERVER_PID=""
  fi
  rm -rf "$E2E_ROOT"
  if [[ $status -ne 0 ]]; then
    echo "E2E FAILED during $CURRENT_STAGE (exit $status)" >&2
  fi
  exit "$status"
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

require_command() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "error: required command not found in PATH: $1" >&2
    echo "Ensure nsh, cargo, rustc, python3, and git are installed and on PATH." >&2
    exit 1
  fi
}

require_command nsh
require_command cargo
require_command rustc
require_command python3
require_command git

run_target() {
  local target="$1"
  CURRENT_STAGE="$target setup"

  rm -rf "$PROJECT" "$HOME_DIR"
  mkdir -p "$PROJECT" "$HOME_DIR" "$CAPTURE_DIR"

  git -C "$PROJECT" init -q -b main
  printf 'initial\n' > "$PROJECT/notes.txt"
  mkdir -p "$PROJECT/src"
  cat > "$PROJECT/src/main.rs" <<'RUST'
fn compute_total() {
    let total = 42; // sum
    println!("total = {total}");
}
RUST
  python3 - "$PROJECT/shot.png" <<'PY'
import base64, sys
open(sys.argv[1], "wb").write(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="
))
PY
  git -C "$PROJECT" add notes.txt src/main.rs shot.png
  git -C "$PROJECT" -c user.name="E2E" -c user.email="e2e@example.test" commit -q -m "init"

  local port_file="$E2E_ROOT/port"
  local server_log="$E2E_ROOT/$target-server.log"
  local server_stderr="$E2E_ROOT/$target-server.stderr"
  local login_log="$E2E_ROOT/$target-login.log"
  local test_log="$E2E_ROOT/$target-test.log"
  local port=""
  local attempts=0

  rm -f "$port_file"
  python3 "$SERVER_SCRIPT" "$port_file" "$server_log" >"$server_stderr" 2>&1 &
  SERVER_PID=$!

  CURRENT_STAGE="$target fake server startup"
  while [[ -z "$port" && $attempts -lt 100 ]]; do
    if [[ -s "$port_file" ]]; then
      port="$(cat "$port_file")"
      break
    fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
      echo "E2E FAILED: $target fake server exited before listening" >&2
      cat "$server_stderr" >&2 2>/dev/null || true
      exit 1
    fi
    sleep 0.05
    attempts=$((attempts + 1))
  done
  if [[ -z "$port" ]]; then
    echo "E2E FAILED: $target fake server did not start" >&2
    cat "$server_stderr" >&2 2>/dev/null || true
    exit 1
  fi

  CURRENT_STAGE="$target login"
  if ! DOT_CODE_HOME="$HOME_DIR" cargo run -q -p dot-code-cli -- \
    login local \
    --api-key fake-e2e-key \
    --provider openai-responses \
    --api-base "http://127.0.0.1:${port}/v1" \
    --model dot-fake \
    --default >"$login_log" 2>&1; then
    echo "E2E FAILED: $target login" >&2
    cat "$login_log" >&2
    exit 1
  fi

  CURRENT_STAGE="$target acceptance"
  local -a args=("$TEST_FILE")
  if [[ "$target" == "desktop" ]]; then
    if [[ "$(uname -s)" == "Darwin" ]]; then
      args+=(--target macos --headless)
    else
      args+=(--target linux --headless)
    fi
  else
    args+=(--target tui)
  fi

  if DOT_CODE_HOME="$HOME_DIR" DOT_CODE_DEV_RELOAD=0 nsh test "${args[@]}" >"$test_log" 2>&1; then
    cat "$test_log"
  else
    local code=$?
    cat "$test_log" >&2
    echo "E2E FAILED: $target acceptance (nsh test exit $code)" >&2
    echo "--- fake server log ---" >&2
    cat "$server_log" >&2 2>/dev/null || true
    cat "$server_stderr" >&2 2>/dev/null || true
    exit "$code"
  fi

  kill "$SERVER_PID" 2>/dev/null || true
  wait "$SERVER_PID" 2>/dev/null || true
  SERVER_PID=""
  echo "E2E PASSED: $target"
}

rm -rf "$E2E_ROOT"
mkdir -p "$E2E_ROOT"

run_target desktop
run_target tui

if [[ -n "$OUT_DIR" ]]; then
  mkdir -p "$OUT_DIR"
  for capture in "$CAPTURE_DIR"/*; do
    if [[ -f "$capture" ]]; then
      cp "$capture" "$OUT_DIR/"
    fi
  done
  echo "Captures saved to $OUT_DIR"
fi

echo "E2E passed: desktop + TUI"
