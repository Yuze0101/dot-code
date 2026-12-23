use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const FONT_SIZES: [(&str, f64); 6] = [
    ("meta", 11.0),
    ("body", 13.0),
    ("title", 15.0),
    ("heading", 18.0),
    ("display", 24.0),
    ("hero", 32.0),
];
const TRACKING: [(&str, f64); 2] = [("label", 0.12), ("caps", 0.18)];
const CONTAINERS: [(&str, f64); 9] = [
    ("menu", 220.0),
    ("compact", 420.0),
    ("reading", 560.0),
    ("panel", 680.0),
    ("dialog", 620.0),
    ("dialog-wide", 760.0),
    ("content", 880.0),
    ("settings", 1120.0),
    ("viewer", 1200.0),
];
const ALLOWED_SPACING: [&str; 7] = ["0", "1", "2", "3", "4", "6", "8"];
const SIZE_KEYWORDS: [&str; 15] = [
    "full", "auto", "fit", "min", "max", "screen", "px", "none", "dvh", "svh", "lvh", "dvw", "svw",
    "lvw", "prose",
];
const OFF_SCALE_TYPE: [&str; 13] = [
    "xs", "sm", "base", "lg", "xl", "2xl", "3xl", "4xl", "5xl", "6xl", "7xl", "8xl", "9xl",
];
const ALLOWED_TRACKING: [&str; 4] = ["tight", "normal", "label", "caps"];
const ALLOWED_LEADING: [&str; 6] = ["none", "tight", "snug", "normal", "relaxed", "loose"];
const TYPE_TOKENS: [&str; 6] = ["meta", "body", "title", "heading", "display", "hero"];
const DISPLAY_TYPE_TOKENS: [&str; 4] = ["title", "heading", "display", "hero"];
const PALETTE: [&str; 24] = [
    "white", "black", "slate", "gray", "zinc", "neutral", "stone", "red", "orange", "amber",
    "yellow", "lime", "green", "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet",
    "purple", "fuchsia", "pink", "rose",
];
const SPACING_PREFIXES: [&str; 18] = [
    "space-x", "space-y", "gap-x", "gap-y", "gap", "px", "py", "pt", "pb", "pl", "pr", "p", "mx",
    "my", "mt", "mb", "ml", "m",
];
const OFFSET_PREFIXES: [&str; 7] = [
    "inset-x", "inset-y", "inset", "top", "right", "bottom", "left",
];
const DIMENSION_PREFIXES: [&str; 7] = ["max-w", "min-w", "max-h", "min-h", "size", "w", "h"];

fn ui_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_source_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.ends_with(".test.ts") || name.ends_with(".test.tsx") {
        return false;
    }
    name.ends_with(".ts") || name.ends_with(".tsx")
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, out);
        } else if is_source_file(&path) {
            out.push(path);
        }
    }
}

fn source_files() -> Vec<PathBuf> {
    let root = ui_root();
    let mut files = Vec::new();
    collect_sources(&root.join("src"), &mut files);
    collect_sources(&root.join("tests"), &mut files);
    for name in ["App.tsx", "Showcase.tsx"] {
        files.push(root.join(name));
    }
    files
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(
            ch,
            '_' | '-' | ':' | '/' | '.' | '[' | ']' | '%' | '!' | '#'
        )
}

fn line_tokens(line: &str) -> Vec<(usize, &str)> {
    let mut tokens = Vec::new();
    let mut start = None;
    for (index, ch) in line.char_indices() {
        if is_token_char(ch) {
            if start.is_none() {
                start = Some(index);
            }
        } else if let Some(begin) = start.take() {
            tokens.push((begin, &line[begin..index]));
        }
    }
    if let Some(begin) = start {
        tokens.push((begin, &line[begin..]));
    }
    tokens
}

fn base_utility(token: &str) -> &str {
    let trimmed = token.trim_matches('!');
    let mut depth = 0;
    let mut split = None;
    for (index, ch) in trimmed.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => depth -= 1,
            ':' if depth == 0 => split = Some(index),
            _ => {}
        }
    }
    match split {
        Some(index) => &trimmed[index + 1..],
        None => trimmed,
    }
}

fn numeric_value_after_prefix<'a>(base: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    let rest = base.strip_prefix('-').unwrap_or(base);
    for prefix in prefixes {
        if let Some(after) = rest
            .strip_prefix(prefix)
            .and_then(|value| value.strip_prefix('-'))
        {
            if !after.is_empty() && after.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
                return Some(after);
            }
            return None;
        }
    }
    None
}

fn dimension_parts(base: &str) -> Option<(&str, &str)> {
    for prefix in DIMENSION_PREFIXES {
        if let Some(value) = base
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix('-'))
        {
            return Some((prefix, value));
        }
    }
    None
}

fn dimension_allowed(_property: &str, value: &str) -> bool {
    if SIZE_KEYWORDS.contains(&value) || CONTAINERS.iter().any(|(name, _)| *name == value) {
        return true;
    }
    if !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()) {
        return true;
    }
    if let Some((top, bottom)) = value.split_once('/')
        && !top.is_empty()
        && !bottom.is_empty()
        && top.chars().all(|ch| ch.is_ascii_digit())
        && bottom.chars().all(|ch| ch.is_ascii_digit())
    {
        return true;
    }
    value == "0.5"
}

fn border_too_wide(base: &str) -> bool {
    let Some(rest) = base.strip_prefix("border-") else {
        return false;
    };
    if matches!(rest.parse::<u32>().ok(), Some(2 | 4 | 8)) {
        return true;
    }
    if let Some(value) = rest.strip_prefix("x-").or_else(|| rest.strip_prefix("y-")) {
        return matches!(value.parse::<u32>().ok(), Some(2 | 4 | 8));
    }
    if let Some((side, width)) = rest.split_once('-')
        && matches!(side, "t" | "r" | "b" | "l" | "s" | "e")
        && matches!(width.parse::<u32>().ok(), Some(4 | 8))
    {
        return true;
    }
    false
}

fn literal_palette_color(base: &str) -> bool {
    let Some((prefix, suffix)) = base.split_once('-') else {
        return false;
    };
    if !matches!(
        prefix,
        "bg" | "text" | "border" | "ring" | "fill" | "stroke" | "from" | "via" | "to"
    ) {
        return false;
    }
    let suffix = suffix.split('/').next().unwrap_or(suffix);
    let suffix = if prefix == "border" {
        ["t", "r", "b", "l", "s", "e"]
            .iter()
            .find_map(|side| suffix.strip_prefix(&format!("{side}-")))
            .unwrap_or(suffix)
    } else {
        suffix
    };
    PALETTE.iter().any(|name| {
        suffix == *name
            || suffix.strip_prefix(*name).is_some_and(|rest| {
                rest.strip_prefix('-').is_some_and(|shade| {
                    !shade.is_empty() && shade.chars().all(|ch| ch.is_ascii_digit())
                })
            })
    })
}

fn token_violation(base: &str) -> Option<&'static str> {
    if base.contains("-[") && base.ends_with(']') {
        return Some("arbitrary value");
    }
    if let Some(name) = base.strip_prefix("text-") {
        let size = name.split('/').next().unwrap_or(name);
        if OFF_SCALE_TYPE.contains(&size) {
            return Some("off-scale type");
        }
    }
    if let Some(name) = base.strip_prefix("tracking-") {
        let name = name.split('/').next().unwrap_or(name);
        if !ALLOWED_TRACKING.contains(&name) {
            return Some("off-scale tracking");
        }
    }
    if let Some(name) = base.strip_prefix("leading-")
        && !ALLOWED_LEADING.contains(&name)
    {
        return Some("off-scale leading");
    }
    if base == "font-sans" || base == "font-serif" {
        return Some("non-mono font");
    }
    if base == "rounded" || base.starts_with("rounded-") {
        return Some("radius");
    }
    if base == "shadow" || base.starts_with("shadow-") {
        return Some("shadow");
    }
    if base == "transition"
        || base.starts_with("transition-")
        || base.starts_with("duration-")
        || base.starts_with("animate-")
        || base.starts_with("ease-")
    {
        return Some("motion");
    }
    if base == "text-primary" {
        return Some("signal text");
    }
    if base == "ring-primary" {
        return Some("focus ring");
    }
    if let Some(value) = base.strip_prefix("opacity-")
        && value.parse::<u32>().ok().is_some_and(|v| v <= 50)
    {
        return Some("faint opacity");
    }
    if border_too_wide(base) {
        return Some("border width");
    }
    if literal_palette_color(base) {
        return Some("literal color");
    }
    if let Some(value) = numeric_value_after_prefix(base, &SPACING_PREFIXES)
        && !ALLOWED_SPACING.contains(&value)
    {
        return Some("spacing");
    }
    if let Some(value) = numeric_value_after_prefix(base, &OFFSET_PREFIXES)
        && !ALLOWED_SPACING.contains(&value)
    {
        return Some("offset");
    }
    if let Some((property, value)) = dimension_parts(base)
        && !dimension_allowed(property, value)
    {
        return Some("dimension");
    }
    None
}

fn scan_file(path: &Path, root: &Path, violations: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let relative = path.strip_prefix(root).unwrap_or(path).display();
    for (line_index, line) in text.lines().enumerate() {
        let line_number = line_index + 1;
        let mut has_mono_or_display = false;
        let mut has_font_display = false;
        let mut has_type = false;
        let mut has_display_type = false;
        let mut has_body = false;
        let mut has_relaxed = false;

        for (start, token) in line_tokens(line) {
            if line[..start].ends_with('\\') {
                continue;
            }
            let base = base_utility(token);
            if let Some(rule) = token_violation(base) {
                violations.push(format!("{relative}:{line_number} {rule}: {base}"));
            }
            if base == "font-mono" || base == "font-display" {
                has_mono_or_display = true;
            }
            if base == "font-display" {
                has_font_display = true;
            }
            if let Some(size) = base.strip_prefix("text-")
                && TYPE_TOKENS.contains(&size)
            {
                has_type = true;
                if DISPLAY_TYPE_TOKENS.contains(&size) {
                    has_display_type = true;
                }
            }
            if base == "text-body" {
                has_body = true;
            }
            if base == "leading-relaxed" {
                has_relaxed = true;
            }
        }

        let inline_text_class =
            line.contains("class=\"") || line.contains("class={'") || line.contains("class={`");
        if line.contains("<Text") && inline_text_class {
            if !has_mono_or_display {
                violations.push(format!(
                    "{relative}:{line_number} Text without mono font: {}",
                    line.trim()
                ));
            }
            if !has_type {
                violations.push(format!(
                    "{relative}:{line_number} Text without type token: {}",
                    line.trim()
                ));
            }
        }
        if has_relaxed && !has_body {
            violations.push(format!(
                "{relative}:{line_number} relaxed leading outside body text: {}",
                line.trim()
            ));
        }
        if has_font_display && !has_display_type {
            violations.push(format!(
                "{relative}:{line_number} font-display below display scale: {}",
                line.trim()
            ));
        }
    }
}

fn approx(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

#[test]
fn nsh_json_keeps_tailwind_token_contract() {
    let root = ui_root();
    let config: Value =
        serde_json::from_str(&fs::read_to_string(root.join("nsh.json")).expect("read nsh.json"))
            .expect("parse nsh.json");
    let tailwind = &config["tailwind"];
    assert_eq!(tailwind["spacing"].as_f64(), Some(4.0));
    assert!(
        tailwind["fontFamily"]["display"]
            .as_str()
            .is_some_and(|family| family.contains("Doto")),
        "display font family must keep Doto first"
    );
    assert!(
        tailwind["fontFamily"]["mono"]
            .as_str()
            .is_some_and(|family| family.contains("JetBrains Mono")),
        "mono font family must keep JetBrains Mono first"
    );

    for (name, expected) in FONT_SIZES {
        let entry = &tailwind["fontSize"][name];
        let size = entry
            .as_array()
            .and_then(|values| values.first())
            .unwrap_or(entry)
            .as_f64()
            .unwrap_or_else(|| panic!("missing font size {name}"));
        assert!(approx(size, expected), "font size {name} is {size}");
    }
    for (name, expected) in TRACKING {
        let value = tailwind["tracking"][name]
            .as_f64()
            .unwrap_or_else(|| panic!("missing tracking {name}"));
        assert!(approx(value, expected), "tracking {name} is {value}");
    }
    for (name, expected) in CONTAINERS {
        let value = tailwind["container"][name]
            .as_f64()
            .unwrap_or_else(|| panic!("missing container {name}"));
        assert!(approx(value, expected), "container {name} is {value}");
    }
    let radii = tailwind["radius"].as_object().expect("radius token map");
    assert!(radii.len() >= 8, "radius map needs square-corner defaults");
    for (name, value) in radii {
        assert_eq!(value.as_f64(), Some(0.0), "radius {name} must be square");
    }
}

#[test]
fn ui_source_follows_design_system_contract() {
    let root = ui_root();
    let mut violations = Vec::new();
    for path in source_files() {
        scan_file(&path, &root, &mut violations);
    }
    assert!(
        violations.is_empty(),
        "style contract violations:\n{}",
        violations.join("\n")
    );
}
