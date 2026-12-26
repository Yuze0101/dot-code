//! Braille dot-matrix welcome lockup: an extruded 3D `dot code` that swings on the y axis.
use crate::tui::state::App;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::sync::LazyLock;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// One braille cell is 2 dots wide and 4 dots tall. Bit masks indexed by (row, col).
const DOT_BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

/// Source glyphs: 5 wide x 7 tall, scaled so every stroke is a 2x2 dot block.
const GLYPH_HEIGHT: usize = 7;
const SCALE: usize = 2;
const LETTER_GAP: usize = 2;
const WORD_GAP: usize = 6;

/// Extrusion depth in dot layers (the z axis).
const DEPTH: usize = 4;
/// Render raster in braille dots (2 dots per cell column, 4 per cell row).
const RASTER_W: usize = 96;
const RASTER_H: usize = 20;
/// Perspective camera distance and focal length in dot units.
const CAMERA: f32 = 230.0;
const FOCAL: f32 = 200.0;
/// Yaw swing amplitude (radians) and rate per 50 ms tick (~6.3 s period).
const SWING: f32 = 0.42;
const SWING_RATE: f32 = 0.05;
/// Light direction (left, top, front) used for the extruded side faces.
const LIGHT: [f32; 3] = [-0.35, -0.28, -0.89];
/// 4x4 Bayer matrix, normalised to (v + 0.5) / 16, to dither brightness at dot level.
const BAYER: [f32; 16] = [
    0.03125, 0.53125, 0.15625, 0.65625, 0.78125, 0.28125, 0.90625, 0.40625, 0.21875, 0.71875,
    0.09375, 0.59375, 0.96875, 0.46875, 0.84375, 0.34375,
];

fn glyph(ch: char) -> [&'static str; GLYPH_HEIGHT] {
    match ch {
        'd' => [
            "....#", "....#", ".####", "#...#", "#...#", "#...#", ".####",
        ],
        'o' => [
            ".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.",
        ],
        't' => [
            "..#..", "..#..", "#####", "..#..", "..#..", "..#..", "..###",
        ],
        'c' => [
            ".....", ".....", ".####", "#....", "#....", "#....", ".####",
        ],
        'e' => [
            ".....", ".....", ".###.", "#...#", "#####", "#....", ".###.",
        ],
        _ => [
            ".....", ".....", ".....", ".....", ".....", ".....", ".....",
        ],
    }
}

/// Extruded voxel model of a dot-matrix word: the 2D dot grid with DEPTH z layers.
struct Model {
    w: i32,
    h: i32,
    occupied: Vec<bool>,
}

impl Model {
    fn at(&self, x: i32, y: i32, z: i32) -> bool {
        (0..self.w).contains(&x)
            && (0..self.h).contains(&y)
            && (0..DEPTH as i32).contains(&z)
            && self.occupied[((z * self.h + y) * self.w + x) as usize]
    }
}

/// Rasterize `text` into a dot grid and extrude each dot DOT_DEPTH layers deep.
fn build_model(text: &str) -> Model {
    let mut columns: Vec<Vec<bool>> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    for (index, ch) in chars.iter().copied().enumerate() {
        if ch == ' ' {
            for _ in 0..WORD_GAP {
                columns.push(vec![false; GLYPH_HEIGHT * SCALE]);
            }
            continue;
        }
        let glyph = glyph(ch);
        for fx in 0..5 {
            for _ in 0..SCALE {
                let mut column = vec![false; GLYPH_HEIGHT * SCALE];
                for fy in 0..GLYPH_HEIGHT {
                    let on = glyph[fy].as_bytes().get(fx) == Some(&b'#');
                    for sy in 0..SCALE {
                        column[fy * SCALE + sy] = on;
                    }
                }
                columns.push(column);
            }
        }
        let next = chars.get(index + 1).copied();
        if next.is_some_and(|next| next != ' ') {
            for _ in 0..LETTER_GAP {
                columns.push(vec![false; GLYPH_HEIGHT * SCALE]);
            }
        }
    }

    let w = columns.len() as i32;
    let h = (GLYPH_HEIGHT * SCALE) as i32;
    let mut occupied = vec![false; (w * h * DEPTH as i32) as usize];
    for x in 0..w {
        for y in 0..h {
            if !columns[x as usize][y as usize] {
                continue;
            }
            for z in 0..DEPTH as i32 {
                occupied[((z * h + y) * w + x) as usize] = true;
            }
        }
    }
    Model { w, h, occupied }
}

static MODEL: LazyLock<Model> = LazyLock::new(|| build_model("dot code"));

/// One braille cell: its character plus a brightness tier (2 = solid front, 1 = dithered).
type Cell = (char, u8);

/// Project the voxel model at yaw `theta` and rasterize it into braille cells.
///
/// Each exposed voxel face gets a lambert term: faces turned to the camera are drawn
/// solid, extruded side faces are ordered-dithered with the 4x4 Bayer matrix, which is
/// what gives the 3D block its lit front and screened sides.
fn render_frame(theta: f32) -> Vec<Vec<Cell>> {
    let mut zbuf = vec![f32::INFINITY; RASTER_W * RASTER_H];
    let mut bright = vec![0f32; RASTER_W * RASTER_H];
    let (sin_t, cos_t) = theta.sin_cos();
    let cx = RASTER_W as f32 / 2.0;
    let cy = RASTER_H as f32 / 2.0;
    let model = &*MODEL;
    let mx = (model.w as f32 - 1.0) / 2.0;
    let my = (model.h as f32 - 1.0) / 2.0;
    let mz = (DEPTH as f32 - 1.0) / 2.0;

    for x in 0..model.w {
        for y in 0..model.h {
            for z in 0..DEPTH as i32 {
                if !model.at(x, y, z) {
                    continue;
                }
                let mut nx = 0i32;
                let mut ny = 0i32;
                let mut nz = 0i32;
                if !model.at(x + 1, y, z) {
                    nx += 1;
                }
                if !model.at(x - 1, y, z) {
                    nx -= 1;
                }
                if !model.at(x, y + 1, z) {
                    ny += 1;
                }
                if !model.at(x, y - 1, z) {
                    ny -= 1;
                }
                if !model.at(x, y, z + 1) {
                    nz += 1;
                }
                if !model.at(x, y, z - 1) {
                    nz -= 1;
                }
                let vx = x as f32 - mx;
                let vy = y as f32 - my;
                let vz = z as f32 - mz;
                let rx = vx * cos_t + vz * sin_t;
                let rz = -vx * sin_t + vz * cos_t;
                let nrx = nx as f32 * cos_t + nz as f32 * sin_t;
                let nrz = -nx as f32 * sin_t + nz as f32 * cos_t;
                let nlen = (nrx * nrx + (ny * ny) as f32 + nrz * nrz).sqrt();
                let nlen = if nlen > 0.0 { nlen } else { 1.0 };
                let lam = (nrx * LIGHT[0] + ny as f32 * LIGHT[1] + nrz * LIGHT[2]) / nlen;
                let nzn = nrz / nlen;
                let zv = rz + CAMERA;
                let scale = FOCAL / zv;
                let sx = (cx + rx * scale).round() as i32;
                let sy = (cy + vy * scale).round() as i32;
                if !(0..RASTER_W as i32).contains(&sx) || !(0..RASTER_H as i32).contains(&sy) {
                    continue;
                }
                let index = sy as usize * RASTER_W + sx as usize;
                if zv < zbuf[index] {
                    zbuf[index] = zv;
                    bright[index] = if nzn < -0.55 {
                        1.0
                    } else if lam > 0.05 {
                        0.62
                    } else {
                        0.34
                    };
                }
            }
        }
    }

    let mut rows = vec![vec![(' ', 0u8); RASTER_W.div_ceil(2)]; RASTER_H.div_ceil(4)];
    for (row, cells) in rows.iter_mut().enumerate() {
        for (col, cell) in cells.iter_mut().enumerate() {
            let mut bits = 0u8;
            let mut level = 0u8;
            for (dy, pair) in DOT_BITS.iter().enumerate() {
                for (dx, bit) in pair.iter().enumerate() {
                    let x = col * 2 + dx;
                    let y = row * 4 + dy;
                    if x >= RASTER_W || y >= RASTER_H {
                        continue;
                    }
                    let index = y * RASTER_W + x;
                    if !zbuf[index].is_finite() || bright[index] <= BAYER[(y % 4) * 4 + (x % 4)] {
                        continue;
                    }
                    bits |= *bit;
                    level = if bright[index] >= 1.0 {
                        2
                    } else {
                        level.max(1)
                    };
                }
            }
            if bits != 0 {
                *cell = (
                    char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' '),
                    level,
                );
            }
        }
    }
    rows
}

fn dot_style(level: u8) -> Style {
    match level {
        2 => Style::default()
            .fg(Color::LightCyan)
            .add_modifier(Modifier::BOLD),
        _ => Style::default().fg(Color::Cyan),
    }
}

fn wordmark_lines(tick: u64) -> Vec<Line<'static>> {
    let theta = SWING * (tick as f32 * SWING_RATE).sin();
    let frame = render_frame(theta);
    frame
        .into_iter()
        .filter(|row| row.iter().any(|(ch, _)| *ch != ' '))
        .map(|row| {
            let mut end = row.len();
            while end > 0 && row[end - 1].0 == ' ' {
                end -= 1;
            }
            let mut spans: Vec<Span<'static>> = vec![Span::raw("  ")];
            let mut run = String::new();
            let mut run_level = 0u8;
            for (ch, level) in &row[..end] {
                let level = if *ch == ' ' { run_level } else { *level };
                if level != run_level {
                    if !run.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut run), dot_style(run_level)));
                    }
                    run_level = level;
                }
                run.push(*ch);
            }
            if !run.is_empty() {
                spans.push(Span::styled(run, dot_style(run_level)));
            }
            Line::from(spans)
        })
        .collect()
}

fn text_width(line: &Line<'_>) -> usize {
    line.spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

fn truncate_width(text: &str, max_width: usize) -> String {
    if UnicodeWidthStr::width(text) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = ch.width().unwrap_or(0);
        if used + width + 1 > max_width {
            break;
        }
        out.push(ch);
        used += width;
    }
    if max_width > 0 {
        out.push('…');
    }
    out
}

pub fn render_welcome(app: &App, width: usize, height: usize) -> Vec<Line<'static>> {
    let dim = Style::default().add_modifier(Modifier::DIM);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines = vec![Line::from("")];
    lines.extend(wordmark_lines(app.tick));
    lines.push(Line::from(Span::styled("  Small dot. Big diff.", dim)));
    if lines.len() >= height {
        return lines;
    }

    lines.push(Line::from(""));
    let model = app
        .current_model()
        .unwrap_or_else(|| "no model".to_string());
    let effort = app.current_effort().unwrap_or_else(|| "auto".to_string());
    let tool = app
        .info
        .as_ref()
        .map(|info| info.tool.as_str())
        .unwrap_or("auto");
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(truncate_width(&model, width.saturating_sub(16)), bold),
        Span::styled(format!(" · {effort} · {tool}"), dim),
    ]));

    if lines.len() + 4 <= height {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            truncate_width(
                "  Enter send · / commands · Ctrl+V image · Ctrl+Q quit",
                width,
            ),
            dim,
        )));
    }

    if lines.len() + 5 <= height {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("  Recent sessions", bold)));
        let recent: Vec<String> = app
            .sessions
            .iter()
            .filter(|meta| !meta.archived)
            .take(4)
            .map(|meta| {
                format!(
                    "  · {}",
                    truncate_width(&meta.title, width.saturating_sub(6))
                )
            })
            .collect();
        if recent.is_empty() {
            lines.push(Line::from(Span::styled("  no saved sessions yet", dim)));
        } else {
            for item in recent {
                if lines.len() >= height {
                    break;
                }
                lines.push(Line::from(item));
            }
        }
    }

    lines
        .into_iter()
        .map(|line| {
            let used = text_width(&line);
            if used <= width {
                line
            } else {
                Line::from(truncate_width(
                    &line
                        .spans
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect::<String>(),
                    width,
                ))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn model_extrudes_the_dot_grid() {
        let model = &*MODEL;
        assert_eq!(model.w, 86, "dot grid width");
        assert_eq!(model.h, 14, "dot grid height");
        let dots = (0..model.w)
            .flat_map(|x| (0..model.h).map(move |y| (x, y)))
            .filter(|&(x, y)| model.at(x, y, 0))
            .count();
        assert!(dots > 200, "the word has real dot coverage: {dots}");
        for x in 0..model.w {
            for y in 0..model.h {
                if model.at(x, y, 0) {
                    for z in 0..DEPTH as i32 {
                        assert!(model.at(x, y, z), "dot ({x},{y}) is extruded through z={z}");
                    }
                }
            }
        }
    }

    #[test]
    fn frame_renders_braille_with_solid_front_and_dithered_sides() {
        let frame = render_frame(0.35);
        assert_eq!(frame.len(), RASTER_H.div_ceil(4));
        assert!(frame.iter().all(|row| row.len() == RASTER_W.div_ceil(2)));
        let mut front = 0usize;
        let mut side = 0usize;
        for row in &frame {
            for (ch, level) in row {
                if *ch == ' ' {
                    continue;
                }
                assert!((0x2801..=0x28FF).contains(&(*ch as u32)));
                match level {
                    2 => front += 1,
                    1 => side += 1,
                    _ => panic!("a lit cell must carry a brightness tier"),
                }
            }
        }
        assert!(front > 40, "solid front-face cells: {front}");
        assert!(side > 10, "dithered extrusion cells: {side}");
    }

    #[test]
    fn wordmark_swings_with_the_tick() {
        let a = plain(&wordmark_lines(0));
        let b = plain(&wordmark_lines(20));
        let c = plain(&wordmark_lines(40));
        for tick in (0..=64).step_by(4) {
            assert_eq!(
                wordmark_lines(tick).len(),
                4,
                "wordmark height stays 4 rows at tick {tick}"
            );
        }
        assert_ne!(a, b, "yaw moves with the tick");
        assert_ne!(b, c, "yaw keeps moving");
        assert!(
            a.iter().any(|line| line
                .chars()
                .any(|ch| (0x2801..=0x28FF).contains(&(ch as u32)))),
            "braille dots are drawn"
        );
        let widest = a
            .iter()
            .chain(b.iter())
            .map(|line| UnicodeWidthStr::width(line.as_str()))
            .max()
            .unwrap_or(0);
        assert!(widest <= 50, "wordmark stays within 50 columns: {widest}");
    }

    #[test]
    fn render_welcome_draws_wordmark_tagline_and_model() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let app = App::new(
            crate::host::Home::at("/tmp/unused-dot-code-home"),
            crate::host::Config::default(),
            Vec::new(),
            tx,
            std::path::PathBuf::from("/tmp"),
        );
        let lines = render_welcome(&app, 100, 32);
        let text = plain(&lines);
        assert!(
            text.iter()
                .any(|line| line.contains("Small dot. Big diff."))
        );
        assert!(
            text.iter().any(|line| line
                .chars()
                .any(|ch| (0x2801..=0x28FF).contains(&(ch as u32)))),
            "braille wordmark is rendered"
        );
        let widest = text
            .iter()
            .map(|line| UnicodeWidthStr::width(line.as_str()))
            .max()
            .unwrap_or(0);
        assert!(widest <= 100, "output respects the width: {widest}");
    }
}
