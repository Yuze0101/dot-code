use ratatui_image::picker::cap_parser::QueryStdioOptions;
use std::time::Instant;

fn main() {
    let timeout_ms: i32 = std::env::args()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(500);
    let start = Instant::now();
    let options = QueryStdioOptions {
        timeout_ms,
        ..Default::default()
    };
    match ratatui_image::picker::Picker::from_query_stdio_with_options(options) {
        Ok(picker) => println!(
            "timeout={timeout_ms}ms -> {:?} font={:?} tmux={} caps={:?} elapsed={:?}",
            picker.protocol_type(),
            picker.font_size(),
            picker.tmux_detected(),
            picker.capabilities(),
            start.elapsed()
        ),
        Err(error) => println!(
            "timeout={timeout_ms}ms -> ERROR {error:?} elapsed={:?}",
            start.elapsed()
        ),
    }
}
