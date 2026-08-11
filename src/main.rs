mod terminal;

use gpui::{
    prelude::*, App, Application, Bounds, Focusable, WindowBounds, WindowOptions, px, size,
};

use terminal::TerminalView;

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(900.0), px(600.0)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| TerminalView::new(cx));
                    window.focus(&view.focus_handle(cx));
                    view
                },
            )
            .unwrap();
        let _ = window;
        cx.activate(true);
    });
}
