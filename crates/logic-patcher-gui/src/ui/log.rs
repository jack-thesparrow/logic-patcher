use super::*;

impl PatcherView {
    /// Move the log scroll offset so the scrollbar thumb's top sits at
    /// `pointer_y - grab_dy` within the track.
    pub(super) fn apply_scrollbar_drag(&mut self, pointer_y: Pixels) {
        let Some(track) = self.scrollbar_track else {
            return;
        };
        let view_h = f32::from(self.log_scroll_handle.bounds().size.height);
        let max_y = f32::from(self.log_scroll_handle.max_offset().y);
        if view_h <= 0.0 || max_y <= 0.0 || f32::from(track.size.height) <= 0.0 {
            return;
        }
        let thumb_h = (view_h / (view_h + max_y)).clamp(0.12, 1.0) * f32::from(track.size.height);
        let travel = (f32::from(track.size.height) - thumb_h).max(0.0);
        if travel <= 0.0 {
            return;
        }
        let top = f32::from(pointer_y - self.scrollbar_grab_dy - track.origin.y).clamp(0.0, travel);
        let frac = top / travel;
        let current = self.log_scroll_handle.offset();
        self.log_scroll_handle
            .set_offset(gpui::Point::new(current.x, px(-frac * max_y)));
    }

    pub(super) fn render_log_header(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cap = self.log_render_cap();
        let total = self.state.logs.len();
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.0)).child("Output Log"))
            .when(total > cap, |el| {
                el.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.text_muted)
                        .child(format!("showing last {cap} of {total} lines")),
                )
            })
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("log-clear-btn")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(11.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.logs.clear();
                                cx.notify();
                            }))
                            .child("Clear"),
                    )
                    .child(
                        div()
                            .id("log-copy-btn")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(11.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                let text = this.state.logs_plain_text();
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                this.state
                                    .set_status(StatusKind::Info, "Log copied to clipboard.");
                                cx.notify();
                            }))
                            .child("Copy"),
                    ),
            )
    }

    /// How many log lines to render: at least 500, and at least ~3 screens
    /// worth at the current log height so taller windows show more history.
    pub(super) fn log_render_cap(&self) -> usize {
        let view_h = f32::from(self.log_scroll_handle.bounds().size.height);
        ((view_h / 17.0) as usize * 3).max(500)
    }

    pub(super) fn render_log_view(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_y = f32::from(self.log_scroll_handle.max_offset().y);
        let cur_y = (-f32::from(self.log_scroll_handle.offset().y)).clamp(0.0, max_y.max(0.0));
        let show_scrollbar = max_y > 1.0;
        let view_h = f32::from(self.log_scroll_handle.bounds().size.height).max(1.0);
        let total_h = view_h + max_y;
        let thumb_frac = (view_h / total_h).clamp(0.12, 1.0);
        let scroll_frac = if max_y > 0.0 { cur_y / max_y } else { 0.0 };
        let top_frac = scroll_frac * (1.0 - thumb_frac);

        div()
            .relative()
            .flex_1()
            .min_h(px(48.0))
            .rounded(px(6.0))
            .bg(theme.well)
            .border_1()
            .border_color(theme.border)
            .flex()
            .overflow_hidden()
            .child(
                div()
                    .id("output-log-scroll")
                    .track_scroll(&self.log_scroll_handle)
                    .flex_1()
                    .h_full()
                    .p(px(8.0))
                    .pr(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .overflow_y_scroll()
                    // Cap rendered lines (adaptively, see log_render_cap):
                    // building thousands of divs every frame is what made
                    // window drag-resize feel laggy. Copy/Clear still
                    // operate on the full log in state.
                    .children(
                        self.state.logs
                            [self.state.logs.len().saturating_sub(self.log_render_cap())..]
                            .iter()
                            .map(|entry| {
                                let color = theme.log_color(entry.kind);
                                if !contains_emoji(&entry.text) {
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.0))
                                        .text_color(color)
                                        .child(entry.text.clone())
                                } else {
                                    // Emoji tokens get the color-emoji font
                                    // as primary (same fix as the name/roll
                                    // inputs); as a fallback it loses to
                                    // monochrome symbol fonts and renders
                                    // whitewashed. Word-sized tokens in a
                                    // wrapping flex row let long lines wrap
                                    // at spaces instead of clipping.
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .text_color(color)
                                        .children(wrap_tokens(&entry.text).into_iter().map(
                                            |(text, emoji)| {
                                                div()
                                                    .flex_shrink_1()
                                                    .min_w(px(0.0))
                                                    .font(if emoji {
                                                        emoji_font()
                                                    } else {
                                                        text_input_font()
                                                    })
                                                    .child(text)
                                            },
                                        ))
                                }
                            }),
                    ),
            )
            .when(show_scrollbar, |el| {
                el.child(
                    div()
                        .id("log-scrollbar")
                        .w(px(14.0))
                        .h_full()
                        .py(px(4.0))
                        .px(px(3.0))
                        .flex()
                        .flex_col()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                // Preserve the grab point within the thumb so
                                // it doesn't jump; clicks on the bare track
                                // center the thumb on the pointer instead.
                                if let Some(track) = this.scrollbar_track {
                                    let view_h =
                                        f32::from(this.log_scroll_handle.bounds().size.height);
                                    let max_y = f32::from(this.log_scroll_handle.max_offset().y);
                                    let track_h = f32::from(track.size.height);
                                    if view_h > 0.0 && max_y > 0.0 && track_h > 0.0 {
                                        let thumb_h =
                                            (view_h / (view_h + max_y)).clamp(0.12, 1.0) * track_h;
                                        let travel = (track_h - thumb_h).max(0.0);
                                        let cur = (-f32::from(this.log_scroll_handle.offset().y))
                                            .clamp(0.0, max_y);
                                        let thumb_top = track.origin.y + px(cur / max_y * travel);
                                        let dy = event.position.y - thumb_top;
                                        this.scrollbar_grab_dy =
                                            if dy >= px(0.0) && dy <= px(thumb_h) {
                                                dy
                                            } else {
                                                px(thumb_h / 2.0)
                                            };
                                    }
                                }
                                this.scrollbar_dragging = true;
                                this.apply_scrollbar_drag(event.position.y);
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .id("log-scrollbar-track")
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(4.0))
                                .bg(theme.surface)
                                .on_prepaint(cx.listener(
                                    |this, event: &gpui::InteractivityPrepaint, _, _| {
                                        this.scrollbar_track = Some(event.bounds);
                                    },
                                ))
                                .child(
                                    div()
                                        .id("log-scrollbar-thumb")
                                        .absolute()
                                        .top(relative(top_frac))
                                        .h(relative(thumb_frac))
                                        .w_full()
                                        .rounded(px(4.0))
                                        .bg(if self.scrollbar_dragging {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        })
                                        .hover(|s| s.bg(theme.accent)),
                                ),
                        ),
                )
            })
    }
}
