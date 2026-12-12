use super::*;

impl PatcherView {
    /// Custom draggable titlebar with hamburger menu and Minimize / Maximize / Close controls.
    pub(super) fn render_titlebar(
        &self,
        theme: ThemeColors,
        maximized: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("titlebar")
            .h(px(36.0))
            .flex_shrink_0()
            .rounded_t(px(12.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("menu-btn")
                            .w(px(32.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .bg(if self.menu_open {
                                theme.row_alt
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(14.0))
                            .text_color(theme.text)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.theme_submenu_open = false;
                                this.menu_open = !this.menu_open;
                                cx.notify();
                            }))
                            // Drawn bars, not the U+2630 glyph: it is missing
                            // from the Windows font fallback chain and
                            // renders as a placeholder box there.
                            .child(if self.menu_open {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child("×")
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.5))
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .id("title-drag-area")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Logic Patcher"),
                    ),
            )
            .child(
                div()
                    .id("titlebar-drag-spacer")
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("win-minimize")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.minimize_window();
                            })
                            .child(
                                div()
                                    .w(px(11.0))
                                    .h(px(1.5))
                                    .rounded(px(1.0))
                                    .bg(theme.text_muted),
                            ),
                    )
                    .child(
                        div()
                            .id("win-maximize")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.zoom_window();
                            })
                            .child(if maximized {
                                div()
                                    .relative()
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .right_0()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded(px(1.5))
                                            .border_1()
                                            .border_color(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded(px(1.5))
                                            .border_1()
                                            .border_color(theme.text_muted)
                                            .bg(theme.surface),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .w(px(11.0))
                                    .h(px(11.0))
                                    .rounded(px(2.0))
                                    .border_1()
                                    .border_color(theme.text_muted)
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.remove_window();
                            })
                            .child("×"),
                    ),
            )
    }

    pub(super) fn render_menu_dropdown(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.menu_anim.clamp(0.0, 1.0);
        // Closing is sequenced: the items fade out first (content_opacity
        // reaches 0 at p=0.25) and only then does the geometry collapse
        // (t stays 1 until p<0.65, then ease-in-out into the button). The
        // old single ease-out curve rushed at the end of closing and the
        // max-height clip visibly cut through half-faded menu text.
        // Opening keeps the previous single-curve morph untouched.
        let (t, content_opacity) = if self.menu_open {
            (ease_out_cubic(p), ease_out_cubic(p))
        } else {
            (
                ease_in_out_cubic((p / 0.65).clamp(0.0, 1.0)),
                smoothstep(((p - 0.25) / 0.5).clamp(0.0, 1.0)),
            )
        };
        // Morphs out of the hamburger button: grows from button width with a
        // pill-like radius that settles into a card, settling up into place.
        let width = 32.0 + (210.0 - 32.0) * t;
        div()
            .id("menu-backdrop")
            .absolute()
            // Starts below the titlebar so the hamburger button itself stays
            // clickable while the menu is open (click again to close).
            .top(px(36.0))
            .bottom_0()
            .left_0()
            .right_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    this.theme_submenu_open = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("menu-popover")
                    .absolute()
                    // Backdrop starts at the titlebar's bottom edge (36px), so
                    // this offset is from there: starts 10px below the
                    // hamburger button, settles 2px below it.
                    .top(px(10.0 - 8.0 * t))
                    .left(px(10.0))
                    .w(px(width))
                    .max_h(px(260.0 * t))
                    .overflow_hidden()
                    .opacity(t)
                    .py(px(4.0 * t))
                    .rounded(px(16.0 - 10.0 * t))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .opacity(content_opacity)
                            .child(
                                div()
                                    .id("menu-extract")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        ExtractTabView::start_extract_and_patch(this, cx)
                                    }))
                                    .child("Extract & Patch Assets…"),
                            )
                            .child(
                                div()
                                    .id("menu-inspect")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspect_selected_or_pick(cx)
                                    }))
                                    .child("Inspect .logic File…"),
                            )
                            .child(
                                div()
                                    .id("menu-verify")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.verify_selected_or_pick(cx)
                                    }))
                                    .child("Verify .logic File…"),
                            )
                            .child(div().my(px(2.0)).h(px(1.0)).bg(theme.border))
                            .child(
                                div()
                                    .id("menu-accent-theme")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.theme_submenu_open = !this.theme_submenu_open;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .w(px(10.0))
                                                    .h(px(10.0))
                                                    .rounded(px(5.0))
                                                    .bg(self.accent_theme.swatch()),
                                            )
                                            .child("Accent Theme"),
                                    )
                                    .child(div().text_color(theme.text_muted).child("▸")),
                            )
                            .child(div().my(px(2.0)).h(px(1.0)).bg(theme.border))
                            .child(
                                div()
                                    .id("menu-about")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.menu_open = false;
                                        this.theme_submenu_open = false;
                                        // Reopening About always starts on the
                                        // normal page; the hidden mode only
                                        // appears in a window where it was
                                        // unlocked.
                                        open_about_window_for(this.accent_theme, window, cx);
                                        cx.notify();
                                    }))
                                    .child("About Logic Patcher"),
                            )
                            .child(
                                div()
                                    .id("menu-updates")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.theme_submenu_open = false;
                                        this.check_updates(cx);
                                    }))
                                    .child("Check for Updates"),
                            ),
                    ),
            )
            .when(self.theme_submenu_open, |el| {
                el.child(
                    div()
                        .id("theme-submenu")
                        .absolute()
                        .top(px(98.0))
                        .left(px(224.0))
                        .w(px(150.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_md()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(AccentTheme::ALL.into_iter().map(|preset| {
                            let selected = self.accent_theme == preset;
                            div()
                                .id(("accent-opt", preset as usize))
                                .px(px(12.0))
                                .py(px(7.0))
                                .text_size(px(12.0))
                                .hover(|s| s.bg(theme.row_alt))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.accent_theme = preset;
                                    this.theme_submenu_open = false;
                                    this.menu_open = false;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .w(px(10.0))
                                                .h(px(10.0))
                                                .rounded(px(5.0))
                                                .bg(preset.swatch()),
                                        )
                                        .child(preset.label()),
                                )
                                .when(selected, |el| {
                                    el.child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded(px(3.0))
                                            .bg(theme.accent),
                                    )
                                })
                        })),
                )
            })
    }
}
