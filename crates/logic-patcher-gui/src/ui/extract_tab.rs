use super::*;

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
