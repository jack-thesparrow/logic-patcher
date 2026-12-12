use super::*;

/// Inspect/verify-tab local view state.
#[derive(Default)]
pub(super) struct InspectTabView {
    /// File picked for inspect/verify, if any.
    pub(super) target: Option<PathBuf>,
}

impl PatcherView {
    pub(super) fn selected_or_pick_logic_file(&self) -> Option<PathBuf> {
        if let Some(target) = &self.inspect_tab.target
            && target.is_file()
        {
            return Some(target.clone());
        }
        if let Some(&idx) = self.state.selected_indices.first()
            && let Some(path) = self.state.active_paths().get(idx)
            && path.is_file()
        {
            return Some(path.clone());
        }
        None
    }

    pub(super) fn pick_inspect_target(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Some(fh) = rfd::AsyncFileDialog::new()
                .add_filter("Logic files", &["logic"])
                .pick_file()
                .await
            {
                let path = fh.path().to_path_buf();
                let _ = this.update(cx, |view, cx| {
                    view.inspect_tab.target = Some(path.clone());
                    view.state.inspect_file(&path);
                    view.log_scroll_handle.scroll_to_bottom();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn inspect_selected_or_pick(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        if self.state.running {
            return;
        }
        if let Some(path) = self.selected_or_pick_logic_file() {
            self.state.inspect_file(&path);
            self.log_scroll_handle.scroll_to_bottom();
            cx.notify();
        }
    }

    pub(super) fn verify_selected_or_pick(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        if self.state.running {
            return;
        }
        if let Some(path) = self.selected_or_pick_logic_file() {
            self.state.verify_file(&path);
            self.log_scroll_handle.scroll_to_bottom();
            cx.notify();
        }
    }
}

impl PatcherView {
    pub(super) fn render_inspect_tab(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        fade: f32,
    ) -> impl IntoElement {
        let file_label = self
            .inspect_tab
            .target
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Drop a .logic file here, or click Choose File…".into());
        let morph = ease_out_cubic(fade);

        div()
            .flex_1()
            .min_h(px(0.0))
            .p(px(12.0))
            .rounded(px(6.0 + (1.0 - morph) * 12.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_muted)
                    .child("Check what student name and roll number are stored inside a .logic file, or verify it matches the fields above."),
            )
            .child(
                div()
                    .id("inspect-drop-zone")
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        if !this.state.running
                            && let Some(path) = paths.paths().first()
                        {
                            this.inspect_tab.target = Some(path.clone());
                            this.state.inspect_file(path);
                            this.log_scroll_handle.scroll_to_bottom();
                            cx.notify();
                        }
                    }))
                    .px(px(10.0))
                    .py(px(12.0))
                    // The drop zone absorbs all leftover slot height: a big,
                    // centered target instead of a dead void under the panel.
                    .flex_1()
                    .min_h(px(52.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .bg(theme.well)
                    .border_1()
                    .border_color(theme.border)
                    .when(self.inspect_tab.target.is_none(), |el| el.border_dashed())
                    .text_size(px(12.0))
                    .text_color(if self.inspect_tab.target.is_some() {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                    .overflow_hidden()
                    .child(div().px(px(6.0)).text_center().child(file_label)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(self.render_tool_btn(
                        "Choose .logic File…",
                        "inspect-choose-btn",
                        theme,
                        cx,
                        |this, cx| this.pick_inspect_target(cx),
                    ))
                    .child(self.render_tool_btn(
                        "Inspect",
                        "inspect-run-btn",
                        theme,
                        cx,
                        |this, cx| this.inspect_selected_or_pick(cx),
                    ))
                    .child(self.render_tool_btn(
                        "Verify Against Name & Roll",
                        "verify-run-btn",
                        theme,
                        cx,
                        |this, cx| this.verify_selected_or_pick(cx),
                    )),
            )
    }
}
