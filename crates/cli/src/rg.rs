//! Minimal `rg` fallback for the Bash/JS preludes when ripgrep is not installed.
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::io::{self, Write};

struct Options {
    patterns: Vec<String>,
    fixed: bool,
    ignore_case: bool,
    line_number: bool,
    files_with_matches: bool,
    files: bool,
    count: bool,
    hidden: bool,
    no_ignore: bool,
    globs: Vec<String>,
    paths: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        patterns: Vec::new(),
        fixed: false,
        ignore_case: false,
        line_number: true,
        files_with_matches: false,
        files: false,
        count: false,
        hidden: false,
        no_ignore: false,
        globs: Vec::new(),
        paths: Vec::new(),
    };
    let mut index = 0usize;
    let mut after_double_dash = false;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        if !after_double_dash && arg == "--" {
            after_double_dash = true;
            continue;
        }
        if !after_double_dash && arg.starts_with('-') && arg.len() > 1 {
            match arg.as_str() {
                "-F" | "--fixed-strings" => options.fixed = true,
                "-i" | "--ignore-case" => options.ignore_case = true,
                "-n" | "--line-number" => options.line_number = true,
                "-l" | "--files-with-matches" => options.files_with_matches = true,
                "--files" => options.files = true,
                "-c" | "--count" => options.count = true,
                "--hidden" => options.hidden = true,
                "--no-ignore" | "-u" => options.no_ignore = true,
                "-H" | "--with-filename" | "-N" | "--no-line-number" => {
                    if matches!(arg.as_str(), "-N" | "--no-line-number") {
                        options.line_number = false;
                    }
                }
                "--color" | "--colors" | "--max-count" | "-m" | "-g" | "--glob" | "-t"
                | "--type" | "--max-depth" | "-A" | "-B" | "-C" | "--context"
                | "--after-context" | "--before-context" => {
                    if matches!(arg.as_str(), "-g" | "--glob") {
                        if let Some(value) = args.get(index) {
                            options.globs.push(value.clone());
                            index += 1;
                        }
                    } else {
                        index += 1;
                    }
                }
                "-e" | "--regexp" => {
                    if let Some(value) = args.get(index) {
                        options.patterns.push(value.clone());
                        index += 1;
                    }
                }
                other if other.starts_with("--glob=") => {
                    options.globs.push(other["--glob=".len()..].to_string());
                }
                other if other.starts_with("--regexp=") => {
                    options
                        .patterns
                        .push(other["--regexp=".len()..].to_string());
                }
                other if other.starts_with("-g") && other.len() > 2 => {
                    options.globs.push(other[2..].to_string());
                }
                other if other.starts_with("-e") && other.len() > 2 => {
                    options.patterns.push(other[2..].to_string());
                }
                other if other.starts_with('-') && !other.starts_with("--") => {
                    for ch in other[1..].chars() {
                        match ch {
                            'F' => options.fixed = true,
                            'i' => options.ignore_case = true,
                            'n' => options.line_number = true,
                            'l' => options.files_with_matches = true,
                            'c' => options.count = true,
                            'H' | 'N' => {}
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if options.patterns.is_empty() && !options.files {
            options.patterns.push(arg.clone());
        } else {
            options.paths.push(arg.clone());
        }
    }
    if options.paths.is_empty() {
        options.paths.push(".".to_string());
    }
    Ok(options)
}

fn build_globs(patterns: &[String]) -> Result<Option<GlobSet>, String> {
    if patterns.is_empty() {
        return Ok(None);
    }
    let mut builder = GlobSetBuilder::new();
    let mut has_any = false;
    for pattern in patterns {
        if let Ok(glob) = GlobBuilder::new(pattern).literal_separator(false).build() {
            builder.add(glob);
            has_any = true;
        }
    }
    if !has_any {
        return Ok(None);
    }
    let set = builder.build().map_err(|error| error.to_string())?;
    Ok(Some(set))
}

fn matches_globs(path: &str, positive: &[String], exclude: Option<&GlobSet>) -> bool {
    if let Some(exclude) = exclude {
        if exclude.is_match(path) {
            return false;
        }
    }
    if positive.is_empty() {
        return true;
    }
    for pattern in positive {
        if let Ok(glob) = GlobBuilder::new(pattern).literal_separator(false).build() {
            let set = glob.compile_matcher();
            if set.is_match(path) {
                return true;
            }
        }
    }
    false
}

pub fn run(args: &[String]) -> i32 {
    let options = match parse_args(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("dot-code rg: {error}");
            return 2;
        }
    };
    let positive_globs: Vec<String> = options
        .globs
        .iter()
        .filter(|pattern| !pattern.starts_with('!'))
        .cloned()
        .collect();
    let negative_globs: Vec<String> = options
        .globs
        .iter()
        .filter_map(|pattern| pattern.strip_prefix('!').map(ToString::to_string))
        .collect();
    let exclude = match build_globs(&negative_globs) {
        Ok(exclude) => exclude,
        Err(error) => {
            eprintln!("dot-code rg: {error}");
            return 2;
        }
    };

    let mut regex = None;
    if !options.patterns.is_empty() {
        let mut pattern = options
            .patterns
            .iter()
            .map(|pattern| {
                if options.fixed {
                    regex::escape(pattern)
                } else {
                    pattern.clone()
                }
            })
            .collect::<Vec<_>>()
            .join("|");
        if pattern.is_empty() {
            pattern = "".to_string();
        }
        match RegexBuilder::new(&pattern)
            .case_insensitive(options.ignore_case)
            .build()
        {
            Ok(built) => regex = Some(built),
            Err(error) => {
                eprintln!("dot-code rg: {error}");
                return 2;
            }
        }
    }

    let mut walker = WalkBuilder::new(&options.paths[0]);
    for path in options.paths.iter().skip(1) {
        walker.add(path);
    }
    walker
        .hidden(!options.hidden)
        .git_ignore(!options.no_ignore)
        .git_global(!options.no_ignore)
        .git_exclude(!options.no_ignore)
        .ignore(!options.no_ignore)
        .parents(!options.no_ignore)
        .require_git(false)
        .sort_by_file_path(|a, b| a.cmp(b));
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut matched_any = false;
    for entry in walker.build().flatten() {
        let path = entry.path();
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let display = path.to_string_lossy();
        let relative = display.strip_prefix("./").unwrap_or(&display).to_string();
        if !matches_globs(&relative, &positive_globs, exclude.as_ref()) {
            continue;
        }
        if options.files {
            let _ = writeln!(out, "{relative}");
            matched_any = true;
            continue;
        }
        let Some(regex) = &regex else {
            continue;
        };
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.iter().take(8192).any(|byte| *byte == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut file_matches = 0usize;
        for (line_index, line) in text.lines().enumerate() {
            if regex.is_match(line) {
                file_matches += 1;
                matched_any = true;
                if options.files_with_matches {
                    break;
                }
                if options.count {
                    continue;
                }
                if options.line_number {
                    let _ = writeln!(out, "{relative}:{}:{line}", line_index + 1);
                } else {
                    let _ = writeln!(out, "{relative}:{line}");
                }
            }
        }
        if options.files_with_matches && file_matches > 0 {
            let _ = writeln!(out, "{relative}");
        } else if options.count && file_matches > 0 {
            let _ = writeln!(out, "{relative}:{file_matches}");
        }
    }
    let _ = out.flush();
    if matched_any { 0 } else { 1 }
}
