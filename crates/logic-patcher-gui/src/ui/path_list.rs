//! Path-list component for the Patch tab: the selected-path rows,
//! list action buttons, and the shared progress bar (also used by
//! the Extract tab).

use super::*;

impl PatcherView {
    pub(super) fn render_path_list(
        &mut self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hint = match self.state.mode {
            InputMode::Folders => "Drop folders here",
            InputMode::Files => "Drop .logic files or folders here",
        };
        // Mode-switch hint morph: old hint drifts/fades out as the new one
        // drifts/fades in (same treatment as the footer button label).
        if hint != self.path_hint_label {
            self.path_hint_prev = Some(std::mem::replace(&mut self.path_hint_label, hint.into()));
            self.path_hint_trans_start = std::time::Instant::now();
        }
        let mut prev_hint: Option<String> = None;
        let mut hint_e = 1.0f32;
        if let Some(prev) = self.path_hint_prev.clone() {
            let p = (self.path_hint_trans_start.elapsed().as_secs_f32() / 0.220).clamp(0.0, 1.0);
            if p >= 1.0 {
                self.path_hint_prev = None;
            } else {
                prev_hint = Some(prev);
                hint_e = ease_in_out_cubic(p);
            }
        }

        div()
            .id("drop-zone")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.state.running {
                    let incoming: Vec<PathBuf> = paths.paths().to_vec();
                    if this.state.add_paths(incoming) > 0 {
                        cx.notify();
                    }
                }
            }))
            .flex_1()
            .min_h(px(20.0))
            .p(px(6.0))
            .rounded(px(6.0))
            .bg(theme.well)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_y_scroll()
            .children(if self.state.active_paths().is_empty() {
                vec![
                    div()
                        .flex_1()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| this.pick_paths(cx)),
                        )
                        .when(prev_hint.is_some(), |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .whitespace_nowrap()
                                    .opacity(1.0 - hint_e)
                                    .mt(px(-4.0 * hint_e))
                                    .child(prev_hint.clone().unwrap()),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .whitespace_nowrap()
                                .opacity(hint_e)
                                .mt(px((1.0 - hint_e) * 4.0))
                                .child(hint),
                        )
                        .into_any_element(),
                ]
            } else {
                self.state
                    .active_paths()
                    .iter()
                    .enumerate()
                    .map(|(idx, path)| {
                        let path_text = path.display().to_string();
                        let row_content: gpui::Div = if contains_emoji(&path_text) {
                            div()
                                .flex()
                                .items_center()
                                .children(emoji_run_elements(&path_text))
                        } else {
                            div().child(path_text)
                        };
                        let selected = self.state.selected_indices.contains(&idx);
                        let bg = if selected {
                            theme.row_selected
                        } else if idx % 2 == 1 {
                            theme.row_alt
                        } else {
                            theme.well
                        };

                        div()
                            .id(("path-row", idx))
                            .flex_shrink_0()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(bg)
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    if this.state.running {
                                        return;
                                    }
                                    if event.click_count == 2 {
                                        this.replace_path_at(idx, cx);
                                    } else {
                                        this.state.toggle_selected(idx);
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(row_content)
                            .into_any_element()
                    })
                    .collect()
            })
    }

    pub(super) fn render_list_buttons(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                self.render_tool_btn("+ Add", "add-paths-btn", theme, cx, |this, cx| {
                    this.pick_paths(cx);
                }),
            )
            .child(self.render_tool_btn(
                "Remove Selected",
                "remove-sel-btn",
                theme,
                cx,
                |this, cx| {
                    if !this.state.running {
                        this.state.remove_selected();
                        cx.notify();
                    }
                },
            ))
            .child(
                self.render_tool_btn("Clear All", "clear-all-btn", theme, cx, |this, cx| {
                    if !this.state.running {
                        this.state.clear_paths();
                        cx.notify();
                    }
                }),
            )
    }

    pub(super) fn render_tool_btn(
        &self,
        label: &'static str,
        id: &'static str,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .hover(|s| s.bg(theme.row_alt))
            .text_size(px(12.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(label)
    }

    pub(super) fn render_progress_bar(&self, theme: ThemeColors) -> impl IntoElement {
        let fraction = self.display_progress.clamp(0.0, 1.0);
        div()
            .flex_shrink_0()
            .relative()
            .h(px(18.0))
            .rounded(px(4.0))
            .bg(theme.well)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .child(div().h_full().w(relative(fraction)).bg(theme.accent))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .child(format!(
                        "{} / {}  files",
                        self.state.completed, self.state.total
                    )),
            )
    }
}
