//! Secondary-window management: About/Pirate opening, raising,
//! bounds, and the main-close observer.
//!
//! Extracted from `about.rs`/`main.rs` so window lifecycle (dedupe of
//! the standalone Pirate window, centered bounds, quit-on-main-close)
//! has exactly one home. About and Pirate are separate root views
//! (`super::about::AboutView`, `super::pirate_view::PirateView`); this
//! module only decides which root a new window gets.

use super::about::AboutView;
use super::pirate_view::PirateView;
use super::*;

use crate::pirate;

/// Centered bounds over the given (main) window; Pirate Mode opens
/// larger so the pixel art has room to breathe.
pub(super) fn about_bounds(window: &Window, pirate: bool) -> Bounds<Pixels> {
    let wb = window.bounds();
    let size = if pirate {
        size(px(560.0), px(420.0))
    } else {
        size(px(400.0), px(225.0))
    };
    Bounds {
        origin: gpui::Point::new(
            wb.origin.x + (wb.size.width - size.width) / 2.0,
            wb.origin.y + (wb.size.height - size.height) / 2.0,
        ),
        size,
    }
}

/// Open (or raise) the About window over the given window.
pub(super) fn open_about_window_for(accent_theme: AccentTheme, window: &Window, cx: &mut App) {
    let bounds = about_bounds(window, false);
    let _ = open_about_window(accent_theme, bounds, cx);
}

/// The standalone Pirate window handle, so pressing the hidden shortcut
/// again raises the existing window instead of stacking duplicates.
static STANDALONE_PIRATE: std::sync::Mutex<Option<AnyWindowHandle>> = std::sync::Mutex::new(None);

/// Open the Pirate easter egg directly (hidden-shortcut entry point).
/// The About window is skipped entirely: no About page exists in this
/// window at any point, and EXIT closes it.
pub(super) fn open_pirate_window_for(accent_theme: AccentTheme, window: &Window, cx: &mut App) {
    let bounds = about_bounds(window, true);
    open_pirate_window_with_bounds(accent_theme, bounds, cx);
}

pub(super) fn open_pirate_window_with_bounds(
    accent_theme: AccentTheme,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) {
    {
        let mut slot = STANDALONE_PIRATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = *slot {
            if cx.windows().contains(&handle) {
                let _ = handle.update(cx, |_, window, _| window.activate());
                return;
            }
            *slot = None;
        }
    }
    let opened = open_pirate_window(accent_theme, bounds, cx);
    let mut slot = STANDALONE_PIRATE.lock().unwrap_or_else(|e| e.into_inner());
    *slot = opened;
}

/// Shared options for both secondary windows (client decorations,
/// transparent titlebar, fixed size, raised above the main window).
fn secondary_window_options(title: &'static str, bounds: Bounds<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("logic-patcher".into()),
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        linux_window_background: LinuxWindowBackground::Transparent,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

fn open_about_window(
    accent_theme: AccentTheme,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let handle = cx.open_window(
        secondary_window_options("About Logic Patcher", bounds),
        |window, cx| {
            let view = cx.new(|cx| AboutView::new(accent_theme, cx));
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            // Raise above the main window instead of opening behind it.
            window.activate();
            view
        },
    );
    handle.ok().map(Into::into)
}

fn open_pirate_window(
    accent_theme: AccentTheme,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let handle = cx.open_window(
        secondary_window_options("Captain's Patcher", bounds),
        |window, cx| {
            let view = cx.new(|cx| PirateView::new_standalone(accent_theme, cx));
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            window.activate();
            view
        },
    );
    handle.ok().map(Into::into)
}

/// Install the quit-on-main-close observer: the main patcher owns every
/// other window (About, the hidden Pirate window), so closing it
/// closes the whole app with it — no secondary window, and no
/// chiptune, can outlive it. The subscription is detached so the
/// observer lives for the app.
pub(crate) fn install_main_close_observer(cx: &App, main_handle: AnyWindowHandle) {
    let main_window_id = main_handle.window_id();
    cx.on_window_closed(move |cx, closed_window_id| {
        if closed_window_id == main_window_id {
            pirate::set_active(false);
            pirate::stop_theme();
            cx.quit();
        }
    })
    .detach();
}

/// Invisible edge & corner hitboxes enabling drag-resizing on Wayland, X11, and Windows.
pub(super) fn render_resize_handles() -> Vec<gpui::AnyElement> {
    let edge = px(5.0);
    let corner = px(10.0);

    vec![
        div()
            .id("resize-top")
            .absolute()
            .top_0()
            .left(corner)
            .right(corner)
            .h(edge)
            .cursor_n_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Top);
            })
            .into_any_element(),
        div()
            .id("resize-bottom")
            .absolute()
            .bottom_0()
            .left(corner)
            .right(corner)
            .h(edge)
            .cursor_s_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Bottom);
            })
            .into_any_element(),
        div()
            .id("resize-left")
            .absolute()
            .left_0()
            .top(corner)
            .bottom(corner)
            .w(edge)
            .cursor_w_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Left);
            })
            .into_any_element(),
        div()
            .id("resize-right")
            .absolute()
            .right_0()
            .top(corner)
            .bottom(corner)
            .w(edge)
            .cursor_e_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Right);
            })
            .into_any_element(),
        div()
            .id("resize-top-left")
            .absolute()
            .top_0()
            .left_0()
            .w(corner)
            .h(corner)
            .cursor_nw_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::TopLeft);
            })
            .into_any_element(),
        div()
            .id("resize-top-right")
            .absolute()
            .top_0()
            .right_0()
            .w(corner)
            .h(corner)
            .cursor_ne_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::TopRight);
            })
            .into_any_element(),
        div()
            .id("resize-bottom-left")
            .absolute()
            .bottom_0()
            .left_0()
            .w(corner)
            .h(corner)
            .cursor_sw_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::BottomLeft);
            })
            .into_any_element(),
        div()
            .id("resize-bottom-right")
            .absolute()
            .bottom_0()
            .right_0()
            .w(corner)
            .h(corner)
            .cursor_se_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::BottomRight);
            })
            .into_any_element(),
    ]
}
