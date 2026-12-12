#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod pirate;
mod state;
mod theme;
mod ui;
mod updater;
mod worker;

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use gpui::LinuxWindowBackground;
use gpui::{
    AnyWindowHandle, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use ui::PatcherView;

fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(820.0), px(640.0)), cx);
        let main_handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Logic Patcher".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(800.0), px(580.0))),
                    app_id: Some("logic-patcher".into()),
                    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                    linux_window_background: LinuxWindowBackground::Transparent,
                    is_movable: true,
                    is_resizable: true,
                    is_minimizable: true,
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(PatcherView::new);
                    let focus_handle = view.read(cx).focus_handle_for_init();
                    window.focus(&focus_handle, cx);
                    view
                },
            )
            .expect("failed to open Logic Patcher window");
        // The main patcher owns every other window (About, the hidden
        // Pirate window): closing it closes the whole app with it, so no
        // secondary window — and no chiptune — can outlive it. The
        // subscription is detached so the observer lives for the app.
        let main_window_id = AnyWindowHandle::from(main_handle).window_id();
        cx.on_window_closed(move |cx, closed_window_id| {
            if closed_window_id == main_window_id {
                pirate::set_active(false);
                pirate::stop_theme();
                cx.quit();
            }
        })
        .detach();
    });
}
