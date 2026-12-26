use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "xtask", about = "Build and packaging helper for dot-code")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Copy worker manifests beside the built binaries for local `cargo run`.
    Stage {
        #[arg(long, value_enum, default_value_t = Profile::Debug)]
        profile: Profile,
    },
    /// Create a self-contained release bundle directory.
    Bundle {
        #[arg(long, value_enum, default_value_t = Profile::Release)]
        profile: Profile,
        #[arg(long, default_value = "dist/dot-code")]
        out: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Profile {
    Debug,
    Release,
}

impl Profile {
    fn dir(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
        }
    }
}

const WORKERS: [&str; 3] = ["bash", "javascript", "sql"];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn target_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("CARGO_TARGET_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(value);
    }
    workspace_root().join("target")
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn stage(root: &Path, profile: Profile) -> Result<PathBuf> {
    let profile_dir = target_dir().join(profile.dir());
    if !profile_dir.is_dir() {
        bail!(
            "Build output not found at {}. Run `cargo build --workspace` first.",
            profile_dir.display()
        );
    }
    let modes_dir = profile_dir.join("code_modes");
    std::fs::create_dir_all(&modes_dir)?;
    for worker in WORKERS {
        let binary = profile_dir.join(exe(&format!("dot-code-{worker}")));
        if !binary.is_file() {
            bail!(
                "Missing worker binary {}; run `cargo build -p dot-code --bin dot-code-{worker}`",
                binary.display()
            );
        }
        let manifest = root.join("src/workers").join(worker).join("plugin.toml");
        let dest = modes_dir.join(format!("{worker}.toml"));
        std::fs::copy(&manifest, &dest)
            .with_context(|| format!("copy {} -> {}", manifest.display(), dest.display()))?;
    }
    if !profile_dir.join(exe("dot-code")).is_file() {
        bail!(
            "Missing main binary {}; run `cargo build --workspace`",
            profile_dir.join(exe("dot-code")).display()
        );
    }
    Ok(profile_dir)
}

fn copy_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to)
        .with_context(|| format!("copy {} -> {}", from.display(), to.display()))?;
    Ok(())
}

fn copy_dir_all(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from).with_context(|| format!("read {}", from.display()))? {
        let entry = entry?;
        let source = entry.path();
        let dest = to.join(entry.file_name());
        if source.is_dir() {
            copy_dir_all(&source, &dest)?;
        } else if source.is_file() {
            copy_file(&source, &dest)?;
        }
    }
    Ok(())
}

fn bundle(root: &Path, profile: Profile, out: &Path) -> Result<()> {
    let profile_dir = stage(root, profile)?;
    if out.exists() {
        std::fs::remove_dir_all(out).with_context(|| format!("remove {}", out.display()))?;
    }
    std::fs::create_dir_all(out)?;
    copy_file(
        &profile_dir.join(exe("dot-code")),
        &out.join(exe("dot-code")),
    )?;
    for worker in WORKERS {
        copy_file(
            &profile_dir.join(exe(&format!("dot-code-{worker}"))),
            &out.join(exe(&format!("dot-code-{worker}"))),
        )?;
        copy_file(
            &profile_dir
                .join("code_modes")
                .join(format!("{worker}.toml")),
            &out.join("code_modes").join(format!("{worker}.toml")),
        )?;
    }
    for extra in ["LICENSE", "THIRD_PARTY_NOTICES.md", "README.md"] {
        let source = root.join(extra);
        if source.is_file() {
            copy_file(&source, &out.join(extra))?;
        }
    }
    let licenses = root.join("licenses");
    if licenses.is_dir() {
        copy_dir_all(&licenses, &out.join("licenses"))?;
    }
    // Bundle niubash as the Bash shell when available (required on Windows).
    let niu_env = std::env::var_os("DOT_CODE_NIU").map(PathBuf::from);
    if let Some(niu) = niu_env.filter(|path| path.is_file()) {
        copy_file(&niu, &out.join("shell").join(exe("niu")))?;
    } else if let Ok(niu) = which_niu() {
        copy_file(&niu, &out.join("shell").join(exe("niu")))?;
    }
    println!("bundled dot-code into {}", out.display());
    Ok(())
}

fn which_niu() -> Result<PathBuf> {
    let path = std::env::var_os("PATH").context("PATH is not set")?;
    let names = if cfg!(windows) {
        ["niu.exe", "niu", "niubash.exe", "niubash"]
    } else {
        ["niu", "niubash", "niu.exe", "niubash.exe"]
    };
    for dir in std::env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    bail!("niubash not found; set DOT_CODE_NIU to its executable path")
}

fn main() -> Result<()> {
    let args = Args::parse();
    let root = workspace_root();
    match args.command {
        Command::Stage { profile } => {
            let dir = stage(&root, profile)?;
            println!(
                "staged code mode manifests in {}",
                dir.join("code_modes").display()
            );
        }
        Command::Bundle { profile, out } => bundle(&root, profile, &out)?,
    }
    Ok(())
}
