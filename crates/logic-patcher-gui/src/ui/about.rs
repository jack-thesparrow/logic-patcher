//! About window view: the normal About page only.
//!
//! Pirate Mode (unlock celebration + pirate page) is a separate root
//! view in `pirate_view`: five quick logo clicks engage pirate mode
//! and swap this root for `PirateView` in the same window via
//! `Window::defer` + `replace_root`; EXIT there swaps back to a fresh
//! `AboutView`. Ctrl+Shift+P here (as in the main window) opens the
//! standalone Pirate window directly and closes this one.

use super::windows::{about_bounds, open_pirate_window_with_bounds};
use super::*;

pub(super) struct AboutView {
    accent_theme: AccentTheme,
    pub(super) focus_handle: FocusHandle,
    logo_clicks: u32,
    logo_last_click: std::time::Instant,
}

impl AboutView {
    pub(super) fn new(accent_theme: AccentTheme, cx: &mut Context<Self>) -> Self {
        // No animation ticker: the About page is static. (The
        // pre-split view ticked only while in pirate modes, which now
        // live in PirateView with its own ticker.)
        Self {
            accent_theme,
            focus_handle: cx.focus_handle(),
            logo_clicks: 0,
            logo_last_click: std::time::Instant::now(),
        }
    }

    /// Five clicks on the logo within 2.5s unlocks Pirate Mode.
    fn on_logo_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        if now.duration_since(self.logo_last_click) > Duration::from_millis(2500) {
            self.logo_clicks = 1;
        } else {
            self.logo_clicks += 1;
        }
        self.logo_last_click = now;
        if self.logo_clicks >= 5 {
            self.logo_clicks = 0;
            self.begin_unlock(window, cx);
        }
    }

    /// Engage pirate mode and swap this window's root to `PirateView`
    /// (deferred until this callback's borrow of the view ends).
    /// Ownership of the engagement transfers to the new root; this
    /// view never disengages on drop.
    fn begin_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::pirate::engage();
        crate::pirate::play_theme(0.8);
        let accent = self.accent_theme;
        window.defer(cx, move |window, cx| {
            window.replace_root(cx, |window, cx| {
                let view = super::pirate_view::PirateView::new_unlocking(accent, cx);
                let focus_handle = view.focus_handle.clone();
                window.focus(&focus_handle, cx);
                view
            });
        });
    }
}

impl Focusable for AboutView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeColors::from_appearance(window.appearance(), self.accent_theme);

        div()
            .id("about-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let mods = &event.keystroke.modifiers;
                if key == "escape" {
                    window.remove_window();
                } else if (mods.control || mods.platform) && mods.shift && key == "p" {
                    // Shortcut: skip the About window entirely — open the
                    // standalone Pirate window and close this one. This
                    // About view never engaged Pirate Mode, so its Drop
                    // cannot stop the new window's chiptune.
                    let accent = this.accent_theme;
                    let bounds = about_bounds(window, true);
                    open_pirate_window_with_bounds(accent, bounds, cx);
                    window.remove_window();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(theme.window_bg)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("about-titlebar")
                    .h(px(32.0))
                    .flex_shrink_0()
                    .rounded_t(px(12.0))
                    .px(px(12.0))
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("about-drag-spacer")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.start_window_move();
                            })
                            .child("About Logic Patcher"),
                    )
                    .child(
                        div()
                            .id("about-win-close")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window())
                            .child("×"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .rounded_b(px(12.0))
                    .px(px(24.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("about-logo")
                                    .w(px(44.0))
                                    .h(px(44.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(8.0))
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.on_logo_click(window, cx);
                                        cx.notify();
                                    }))
                                    .child(div().text_size(px(24.0)).child("⚓")),
                            )
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("Logic Patcher  v{}", env!("CARGO_PKG_VERSION"))),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_muted)
                                    .child("Binary .logic identity patcher — touches only TC_STRING."),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .child("by Rahul Tudu"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(14.0))
                                    .text_size(px(12.0))
                                    .child(
                                        div()
                                            .id("about-gh-link")
                                            .text_color(theme.accent)
                                            .cursor_pointer()
                                            .on_click(|_, _, _| {
                                                let _ = open::that("https://github.com/jack-thesparrow");
                                            })
                                            .child("github.com/jack-thesparrow"),
                                    )
                                    .child(
                                        div()
                                            .id("about-rel-link")
                                            .text_color(theme.accent)
                                            .cursor_pointer()
                                            .on_click(|_, _, _| {
                                                let _ = open::that(
                                                    "https://github.com/jack-thesparrow/logic-patcher/releases",
                                                );
                                            })
                                            .child("Releases"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("about-close-btn")
                            .w(px(90.0))
                            .py(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window())
                            .child("Close"),
                    ),
            )
            .into_any_element()
    }
}
