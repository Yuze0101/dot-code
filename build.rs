//! Stage the worker manifests beside Cargo's binaries for local runs/tests and
//! declare the optional `duckdb_batch` cfg used by the SQL worker.
use std::{env, fs, path::PathBuf};

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest dir"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let profile = out
        .ancestors()
        .find(|p| p.ends_with("build"))
        .and_then(|p| p.parent())
        .expect("Cargo profile directory");
    let dir = profile.join("code_modes");
    fs::create_dir_all(&dir).expect("Create code mode registry");
    println!("cargo:rustc-check-cfg=cfg(duckdb_batch)");
    for id in ["bash", "javascript", "sql"] {
        let source = root.join("src/workers").join(id).join("plugin.toml");
        println!("cargo:rerun-if-changed={}", source.display());
        fs::copy(&source, dir.join(format!("{id}.toml")))
            .unwrap_or_else(|error| panic!("copy {}: {error}", source.display()));
    }
}
