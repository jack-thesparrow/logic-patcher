use super::*;

/// Extract-tab view marker: the tab carries no local state (the
/// output directory lives in `PatcherState`), so this type
/// namespaces its start handler as an associated function.
pub(super) struct ExtractTabView;

impl ExtractTabView {
    pub(super) fn start_extract_and_patch(view: &mut PatcherView, cx: &mut Context<PatcherView>) {
        view.menu_open = false;
        if view.state.running {
            return;
        }
        view.state.name_invalid = view.state.name.trim().is_empty();
        view.state.roll_invalid = view.state.roll.trim().is_empty();
        if view.state.name_invalid || view.state.roll_invalid {
            view.state.logs.push(LogEntry {
                kind: LogKind::Error,
                text: "ERROR: enter Full Name and Roll Number before extracting assets.".into(),
            });
            view.state.set_status(
                StatusKind::InvalidInput,
                "Extract requires Full Name and Roll Number.",
            );
            cx.notify();
            return;
        }

        let identity =
            StudentIdentity::new(view.state.name.trim().into(), view.state.roll.trim().into());
        if let Err(err) = identity.validate() {
            view.state.logs.push(LogEntry {
                kind: LogKind::Error,
                text: format!("ERROR: {err}"),
            });
            view.state
                .set_status(StatusKind::Error, format!("Extract failed: {err}"));
            cx.notify();
            return;
        }

        if view.state.output_dir.is_some() {
            let target_dir = view.state.output_dir.clone().unwrap();
            view.display_progress = 0.0;
            let job = JobHandle::spawn_extract(
                target_dir.clone(),
                identity,
                view.state.options.clone(),
                CancelToken::default(),
            );
            view.state.begin_run(job.cancel_token(), target_dir.clone());
            view.state.logs.push(LogEntry {
                kind: LogKind::Header,
                text: format!(
                    "── Extracting & patching assets to {}",
                    target_dir.display()
                ),
            });
            cx.notify();
            view.poll_job(job, cx);
        } else {
            cx.spawn(async move |this, cx| {
                if let Some(fh) = rfd::AsyncFileDialog::new().pick_folder().await {
                    let target_dir = fh.path().join("logic-patcher-assets");
                    let _ = this.update(cx, |view, cx| {
                        view.display_progress = 0.0;
                        let job = JobHandle::spawn_extract(
                            target_dir.clone(),
                            identity,
                            view.state.options.clone(),
                            CancelToken::default(),
                        );
                        view.state.begin_run(job.cancel_token(), target_dir.clone());
                        view.state.logs.push(LogEntry {
                            kind: LogKind::Header,
                            text: format!(
                                "── Extracting & patching assets to {}",
                                target_dir.display()
                            ),
                        });
                        cx.notify();
                        view.poll_job(job, cx);
                    });
                }
            })
            .detach();
        }
    }
}

impl PatcherView {
    pub(super) fn render_extract_tab(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        fade: f32,
    ) -> impl IntoElement {
        let out_label = self
            .state
            .output_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Ask where to save (creates logic-patcher-assets/)".into());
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
                    .child("Extract the built-in .logic template files into a folder and patch them with your Name and Roll Number above."),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.text_muted)
                            .text_center()
                            .child(
                                if let Some(dir) = &self.state.output_dir {
                                    format!("Assets will be written to\n{}", dir.display())
                                } else {
                                    "You’ll choose where to save when you start.".to_string()
                                },
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(12.0))
                    .child(div().text_color(theme.text_muted).child("Save to:"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(theme.well)
                            .border_1()
                            .border_color(theme.border)
                            .text_color(if self.state.output_dir.is_some() {
                                theme.text
                            } else {
                                theme.text_muted
                            })
                            .overflow_hidden()
                            .child(out_label),
                    )
                    .child(self.render_tool_btn(
                        "Browse…",
                        "extract-browse-btn",
                        theme,
                        cx,
                        |this, cx| this.pick_output_dir(cx),
                    ))
                    .when(self.state.output_dir.is_some(), |el| {
                        el.child(self.render_tool_btn(
                            "Reset",
                            "extract-reset-btn",
                            theme,
                            cx,
                            |this, cx| {
                                if !this.state.running {
                                    this.state.output_dir = None;
                                    cx.notify();
                                }
                            },
                        ))
                    }),
            )
    }
}
