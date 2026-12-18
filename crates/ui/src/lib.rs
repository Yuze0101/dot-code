//! The Dot Code UI: the root component `nsh.json` names, drawn with
//! `nsh-glyph` on every NSH target.

use dot_code_host::Host;
use nsh_base::theme;
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;
use nsh_glyph as ui;

/// The app's UI set: what a TSX entry may import from `dot-code-ui/native`.
#[native_module("dot-code-ui/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

fn session_summary() -> String {
    match Host::open().and_then(|host| host.sessions()) {
        Ok(sessions) => format!("{} SESSIONS", sessions.len()),
        Err(error) => format!("HOST {error}"),
    }
}

/// The application's root component: the first window's content on the
/// desktops, the app's screen off them.
#[component]
pub fn App() -> impl IntoElement {
    let summary = signal(String::new());
    let content = move || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(
                view()
                    .flex_1()
                    .p_safe_area()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .child(text("DOT CODE").text_size(px(28.0)))
                    .child(ui::badge("SHELL"))
                    .child(
                        ui::button("SESSIONS")
                            .on_press(move || summary.update(|value| *value = session_summary())),
                    )
                    .child(text(move || summary.get())),
            )
    };
    app_window().id("main").content(content)
}
