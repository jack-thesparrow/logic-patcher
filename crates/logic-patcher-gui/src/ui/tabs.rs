use super::*;

impl PatcherView {
    pub(super) fn render_update_banner(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        match &self.state.update_status {
            UpdateStatus::Available {
                version,
                release_url,
                asset_url,
            } => {
                let target_url = asset_url.clone().unwrap_or_else(|| release_url.clone());
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.accent)
                    .text_size(px(12.0))
                    .child(format!(
                        "Logic Patcher {version} is available (upgrade via apt/winget/brew or download)"
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("open-release-btn")
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(theme.accent)
                                    .text_color(theme.accent_text)
                                    .cursor_pointer()
                                    .on_click(move |_, _, _| {
                                        let _ = open::that(&target_url);
                                    })
                                    .child("Download"),
                            )
                            .child(
                                div()
                                    .id("dismiss-update-btn")
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(theme.well)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state.update_status = UpdateStatus::Idle;
                                        cx.notify();
                                    }))
                                    .child("Dismiss"),
                            ),
                    )
            }
            UpdateStatus::Failed(err) => div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.danger)
                .text_color(theme.danger)
                .text_size(px(12.0))
                .child(format!("Update check failed: {err}"))
                .child(
                    div()
                        .id("dismiss-err-btn")
                        .px(px(6.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.update_status = UpdateStatus::Idle;
                            cx.notify();
                        }))
                        .child("×"),
                ),
            _ => div(),
        }
    }

    pub(super) fn render_task_tabs(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pill_left = (self.tab_anim / 3.0).clamp(0.0, 2.0 / 3.0);

        div()
            .relative()
            .flex_shrink_0()
            .p(px(3.0))
            .rounded(px(7.0))
            .bg(theme.well)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .top(px(3.0))
                    .bottom(px(3.0))
                    .left(relative(pill_left))
                    .w(relative(1.0 / 3.0))
                    .px(px(3.0))
                    .child(
                        div()
                            .size_full()
                            .rounded(px(5.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border),
                    ),
            )
            .child(self.render_tab_btn("Patch Files", "tab-patch", ActiveTab::Patch, theme, cx))
            .child(self.render_tab_btn(
                "Inspect & Verify",
                "tab-inspect",
                ActiveTab::InspectVerify,
                theme,
                cx,
            ))
            .child(self.render_tab_btn(
                "Extract Assets",
                "tab-extract",
                ActiveTab::Extract,
                theme,
                cx,
            ))
    }

    pub(super) fn render_tab_btn(
        &self,
        label: &'static str,
        id: &'static str,
        tab: ActiveTab,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_tab == tab;
        div()
            .id(id)
            .relative()
            .flex_1()
            .py(px(5.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active { theme.text } else { theme.text_muted })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.state.running && this.active_tab != tab {
                    this.prev_tab = Some(this.active_tab);
                    this.tab_trans_start = std::time::Instant::now();
                    this.active_tab = tab;
                }
                cx.notify();
            }))
            .child(label)
    }

    /// One tab's content, used for both the incoming panel and (absolutely
    /// positioned underneath, fading out) the outgoing panel during the
    /// 240ms crossfade.
    pub(super) fn render_tab_content(
        &mut self,
        tab: ActiveTab,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        opacity: f32,
        dy: f32,
        absolute: bool,
    ) -> gpui::AnyElement {
        let mut wrap = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .opacity(opacity.clamp(0.0, 1.0))
            .mt(px(dy));
        wrap = if absolute {
            wrap.absolute().inset_0()
        } else {
            wrap.flex_1().min_h(px(0.0))
        };
        match tab {
            ActiveTab::Patch => wrap
                .child(self.render_mode_row(theme, cx))
                .child(self.render_path_list(theme, cx))
                .child(self.render_list_buttons(theme, cx))
                .child(self.render_progress_bar(theme))
                // Options is an overlay dropdown, not in-flow content: it
                // floats over the path list (with a click-catching backdrop
                // behind it) so opening it never pushes the list buttons,
                // progress bar, or drop region out of the slot.
                .when(self.patch_tab.options_anim > 0.01, |el| {
                    el.child(
                        div()
                            .id("options-backdrop")
                            .absolute()
                            // Starts below the mode row so the Options
                            // toggle itself stays clickable while open —
                            // click again to close, like the hamburger.
                            .top(px(32.0))
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.patch_tab.options_open = false;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(self.render_options_panel(theme, cx))
                })
                .into_any_element(),
            ActiveTab::InspectVerify => wrap
                .child(self.render_inspect_tab(theme, cx, opacity))
                .into_any_element(),
            ActiveTab::Extract => wrap
                .child(self.render_extract_tab(theme, cx, opacity))
                .child(self.render_progress_bar(theme))
                .into_any_element(),
        }
    }
}
