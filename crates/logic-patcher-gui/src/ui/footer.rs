use super::*;

impl PatcherView {
    pub(super) fn render_footer(
        &mut self,
        theme: ThemeColors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let running = self.state.running;
        let show_open_output = !running && self.state.last_output_dir.is_some();

        // Footer primary-button label morph: whenever the label changes
        // (tab switch, Dry Run toggle, run start/cancel) the old text
        // slides/fades out as the new one slides/fades in, and the button
        // width eases between the two measured label widths.
        let cur_label: String = if running {
            "Cancel".into()
        } else {
            match self.active_tab {
                ActiveTab::Patch => {
                    if self.state.options.dry_run {
                        "Dry Run".into()
                    } else {
                        "Patch Files".into()
                    }
                }
                ActiveTab::InspectVerify => "Verify File".into(),
                ActiveTab::Extract => "Extract & Patch".into(),
            }
        };
        if cur_label != self.footer_label {
            self.footer_prev_label =
                Some(std::mem::replace(&mut self.footer_label, cur_label.clone()));
            self.footer_trans_start = std::time::Instant::now();
        }
        let mut prev_label: Option<String> = None;
        let mut label_e = 1.0f32;
        if let Some(prev) = self.footer_prev_label.clone() {
            let p = (self.footer_trans_start.elapsed().as_secs_f32() / 0.220).clamp(0.0, 1.0);
            if p >= 1.0 {
                self.footer_prev_label = None;
            } else {
                prev_label = Some(prev);
                label_e = ease_in_out_cubic(p);
            }
        }
        let measure = |window: &mut Window, text: &str| -> f32 {
            let mut font = gpui::font(".SystemUIFont");
            font.weight = FontWeight::SEMIBOLD;
            f32::from(
                window
                    .text_system()
                    .layout_line(
                        text,
                        px(13.0),
                        &[TextRun {
                            len: text.len(),
                            font,
                            color: gpui::black(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                            letter_spacing: None,
                        }],
                    )
                    .width,
            )
        };
        let cur_w = measure(window, &cur_label);
        let btn_w = match &prev_label {
            Some(prev) => {
                let prev_w = measure(window, prev);
                prev_w + (cur_w - prev_w) * label_e
            }
            None => cur_w,
        } + 36.0;

        // Pirate Mode recolours ordinary status text at presentation time;
        // the underlying state strings are untouched.
        let status_display = if crate::pirate::is_active() {
            crate::pirate::status_message(self.state.status_kind, &self.state.status_text, running)
        } else {
            self.state.status_text.clone()
        };
        let status_content: gpui::Div = if contains_emoji(&status_display) {
            div()
                .h_full()
                .flex()
                .items_center()
                .children(emoji_run_elements(&status_display))
        } else {
            div().child(status_display)
        };

        div()
            .flex_shrink_0()
            .pt(px(2.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .overflow_hidden()
                    .child(status_content),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(show_open_output, |el| {
                        let out_dir = self.state.last_output_dir.clone();
                        el.child(
                            div()
                                .id("open-output-btn")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(5.0))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .hover(|s| s.bg(theme.row_alt))
                                .text_size(px(12.0))
                                .cursor_pointer()
                                .on_click(move |_, _, _| {
                                    if let Some(dir) = &out_dir {
                                        let _ = open::that(dir);
                                    }
                                })
                                .child("Open Output Folder"),
                        )
                    })
                    .child(
                        div()
                            .id("run-cancel-btn")
                            .relative()
                            .overflow_hidden()
                            .w(px(btn_w))
                            .h(px(34.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .bg(if running { theme.danger } else { theme.accent })
                            .text_color(theme.accent_text)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.state.running {
                                    this.state.request_cancel();
                                } else {
                                    match this.active_tab {
                                        ActiveTab::Patch => this.start_run(cx),
                                        ActiveTab::InspectVerify => {
                                            this.verify_selected_or_pick(cx)
                                        }
                                        ActiveTab::Extract => {
                                            ExtractTabView::start_extract_and_patch(this, cx)
                                        }
                                    }
                                }
                            }))
                            .when(prev_label.is_some(), |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .whitespace_nowrap()
                                        .opacity(1.0 - label_e)
                                        .mt(px(-5.0 * label_e))
                                        .child(prev_label.clone().unwrap()),
                                )
                            })
                            .child(
                                div()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .whitespace_nowrap()
                                    .opacity(label_e)
                                    .mt(px((1.0 - label_e) * 5.0))
                                    .child(cur_label.clone()),
                            ),
                    ),
            )
    }
}
