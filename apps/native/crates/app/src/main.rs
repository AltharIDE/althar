//! The native desktop app. For now, a window that opens: the shell, the store and the screens come in waves
//! (docs/plans/native.md).

use gpui_kit::*;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Empty))
            .detach_and_log_err(cx);
    });
}
