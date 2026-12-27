//! Fixed jobs strip between the transcript and the composer.
use super::{
    SLAB_BG, dim_style, error_style, fill_slab, success_style, truncate_display, warn_style,
};
use crate::core::code_mode::jobs::JobView;
use crate::model::jobs::{job_glyph, job_status_text};
use crate::tui::state::{App, ClickAction, ClickRegion, JOB_TOAST_TTL};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

/// Maximum strip rows: tall terminals show details, short ones one line.
pub(super) fn max_strip_lines(area_height: u16) -> usize {
    if area_height >= 20 { 3 } else { 1 }
}

pub(super) struct StripLine {
    pub line: Line<'static>,
    pub job_id: Option<u64>,
}

fn toast_style(job: &JobView) -> Style {
    if job.state == "exited" && job.exit_code == Some(0) {
        success_style()
    } else if job.state == "lost" {
        warn_style()
    } else {
        error_style()
    }
}

fn colored_line(parts: Vec<(String, Style)>, right: &str, width: usize) -> Line<'static> {
    let left_width: usize = parts
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum();
    let right_width = UnicodeWidthStr::width(right);
    let show_right = right_width > 0 && left_width + right_width + 2 <= width;
    let max_left = if show_right {
        width.saturating_sub(right_width + 1)
    } else {
        width
    };
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for (text, style) in parts {
        if used >= max_left {
            break;
        }
        let clipped = truncate_display(&text, max_left - used);
        if clipped.is_empty() {
            break;
        }
        used += UnicodeWidthStr::width(clipped.as_str());
        spans.push(Span::styled(clipped, style));
    }
    if show_right {
        let pad = width.saturating_sub(used + right_width);
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        spans.push(Span::styled(right.to_string(), dim_style()));
    }
    Line::from(spans)
}

fn running_parts(job: &JobView, command_width: usize) -> Vec<(String, Style)> {
    let lifetime_style = if job.lifetime.as_str() == "session" {
        success_style()
    } else {
        dim_style()
    };
    vec![
        ("  ".to_string(), dim_style()),
        ("● ".to_string(), success_style()),
        (format!("j{:04}", job.id), Style::default()),
        (" · ".to_string(), dim_style()),
        (job.lifetime.as_str().to_string(), lifetime_style),
        (" · ".to_string(), dim_style()),
        (
            truncate_display(&job.command, command_width.max(4)),
            Style::default(),
        ),
        (" · ".to_string(), dim_style()),
        (format!("{}s", job.elapsed_s), dim_style()),
    ]
}

fn toast_parts(job: &JobView, command_width: usize) -> Vec<(String, Style)> {
    let style = toast_style(job);
    vec![
        ("  ".to_string(), dim_style()),
        (format!("{} ", job_glyph(job)), style),
        (format!("j{:04}", job.id), Style::default()),
        (" · ".to_string(), dim_style()),
        (job_status_text(job), style),
        (" · ".to_string(), dim_style()),
        (
            truncate_display(&job.command, command_width.max(4)),
            Style::default(),
        ),
    ]
}

/// Build the strip rows for the current state. Empty when there is nothing
/// to show (the layout keeps the existing blank separator row).
pub(super) fn strip_lines(app: &App, width: u16, max_lines: usize) -> Vec<StripLine> {
    let width = width as usize;
    let max_lines = max_lines.max(1);
    let running = &app.jobs_running;
    let toast = app
        .jobs_toasts
        .iter()
        .filter(|toast| toast.at.elapsed() < JOB_TOAST_TTL)
        .next_back();
    if running.is_empty() && toast.is_none() {
        return Vec::new();
    }
    let mut lines = Vec::new();

    if width < 70 {
        if let Some(job) = running.first() {
            let left = if running.len() == 1 {
                format!(
                    "  ● j{:04} · {} · {} · {}s",
                    job.id,
                    job.lifetime.as_str(),
                    truncate_display(&job.command, width.saturating_sub(34)),
                    job.elapsed_s
                )
            } else {
                format!(
                    "  ● {} running · j{:04} {} · +{}",
                    running.len(),
                    job.id,
                    truncate_display(&job.command, width.saturating_sub(32)),
                    running.len() - 1
                )
            };
            lines.push(StripLine {
                line: colored_line(
                    vec![
                        ("  ".to_string(), dim_style()),
                        (
                            left.trim_start().to_string(),
                            if running.len() == 1 {
                                Style::default()
                            } else {
                                success_style()
                            },
                        ),
                    ],
                    "/jobs",
                    width,
                ),
                job_id: Some(job.id),
            });
        }
        if lines.len() < max_lines
            && let Some(toast) = toast
        {
            let job = &toast.job;
            lines.push(StripLine {
                line: colored_line(
                    toast_parts(job, width.saturating_sub(32)),
                    if running.is_empty() { "/jobs" } else { "" },
                    width,
                ),
                job_id: Some(job.id),
            });
        }
        return lines;
    }

    let reserve_toast = toast.is_some() && max_lines >= 2;
    let run_budget = if reserve_toast {
        max_lines - 1
    } else {
        max_lines
    };
    if !running.is_empty() && run_budget >= 1 {
        let (show, omitted) = if running.len() <= run_budget {
            (running.len(), 0)
        } else {
            let show = run_budget.saturating_sub(1);
            (show, running.len() - show)
        };
        for (index, job) in running.iter().take(show).enumerate() {
            lines.push(StripLine {
                line: colored_line(
                    running_parts(job, width.saturating_sub(44)),
                    if index == 0 { "/jobs" } else { "" },
                    width,
                ),
                job_id: Some(job.id),
            });
        }
        if omitted > 0 {
            let first = &running[show.min(running.len().saturating_sub(1))];
            let parts = if show == 0 {
                vec![
                    ("  ".to_string(), dim_style()),
                    (format!("● {} running", running.len()), success_style()),
                    (" · ".to_string(), dim_style()),
                    (
                        format!(
                            "j{:04} {}",
                            first.id,
                            truncate_display(&first.command, width.saturating_sub(42))
                        ),
                        Style::default(),
                    ),
                ]
            } else {
                vec![
                    ("  ".to_string(), dim_style()),
                    (format!("● +{omitted} more running",), success_style()),
                ]
            };
            lines.push(StripLine {
                line: colored_line(parts, "/jobs", width),
                job_id: None,
            });
        }
    }
    if lines.len() < max_lines
        && let Some(toast) = toast
    {
        let job = &toast.job;
        lines.push(StripLine {
            line: colored_line(
                toast_parts(job, width.saturating_sub(46)),
                if running.is_empty() { "/jobs" } else { "" },
                width,
            ),
            job_id: Some(job.id),
        });
    }
    lines
}

pub(super) fn draw_jobs_strip(frame: &mut Frame, area: Rect, app: &mut App, lines: Vec<StripLine>) {
    if area.height == 0 || lines.is_empty() {
        return;
    }
    fill_slab(frame, area);
    let text_lines: Vec<Line<'static>> = lines.iter().map(|line| line.line.clone()).collect();
    frame.render_widget(
        Paragraph::new(Text::from(text_lines)).style(Style::default().bg(SLAB_BG)),
        area,
    );
    for (index, line) in lines.iter().enumerate() {
        if index as u16 >= area.height {
            break;
        }
        app.view.click_regions.push(ClickRegion {
            rect: Rect::new(area.x, area.y + index as u16, area.width, 1),
            action: ClickAction::OpenJobsOverlay(line.job_id),
        });
    }
}
