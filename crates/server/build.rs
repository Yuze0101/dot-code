#[path = "src/build_id.rs"]
mod build_id;

use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .and_then(|path| path.parent())
        .unwrap()
        .to_path_buf();
    for path in build_id::watched_paths(&repo_root) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    match build_id::source_fingerprint(&repo_root) {
        Ok(id) => println!("cargo:rustc-env=DOT_CODE_SERVER_BUILD_ID={id}"),
        Err(error) => panic!("cannot compute server build id: {error}"),
    }
}
