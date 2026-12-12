//! Patch tab: own view state (options dropdown), its handlers
//! (start run, path picking/replacing, output-dir picking), and its
//! rendering (mode row, options panel, path list, list buttons,
//! progress bar). Shared state (identity fields, logs, job lifecycle)
//! stays in the root `PatcherView`/`PatcherState`; tab handlers are
//! `PatcherView` extension methods in this file.

use super::*;

/// Patch-tab local view state.
#[derive(Default)]
pub(super) struct PatchTabView {
    /// Options dropdown open?
    pub(super) options_open: bool,
    /// Animated open amount (0..=1), stepped in the root animator.
    pub(super) options_anim: f32,
}

impl PatcherView {
    pub(super) fn pick_paths(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        let mode = self.state.mode;
        cx.spawn(async move |this, cx| {
            let picked: Vec<PathBuf> = match mode {
                InputMode::Folders => rfd::AsyncFileDialog::new()
                    .pick_folders()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|fh| fh.path().to_path_buf())
                    .collect(),
                InputMode::Files => rfd::AsyncFileDialog::new()
                    .add_filter("Logic files", &["logic"])
                    .pick_files()
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|fh| fh.path().to_path_buf())
                    .collect(),
            };
            let _ = this.update(cx, |view, cx| {
                if view.state.add_paths(picked) > 0 {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Drive a [`JobHandle`] on the GPUI executor: poll every 16 ms,
    /// apply drained events to state, stop on `Finished` (or when the
    /// state is no longer running and nothing arrived).
    pub(super) fn start_run(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        let identity = match self.state.validate_inputs() {
            Ok(id) => id,
            Err(msg) => {
                self.state.logs.push(LogEntry {
                    kind: LogKind::Error,
                    text: format!("ERROR: {msg}"),
                });
                self.state
                    .set_status(StatusKind::InvalidInput, format!("Error: {msg}"));
                cx.notify();
                return;
            }
        };

        let out_dir = self.state.output_dir.clone().unwrap_or_else(|| {
            let first = &self.state.active_paths()[0];
            let base = if first.is_dir() {
                first.as_path()
            } else {
                first.parent().unwrap_or(first.as_path())
            };
            if self.state.options.in_place {
                base.to_path_buf()
            } else {
                base.join("replaced_output")
            }
        });

        self.display_progress = 0.0;
        let job = JobHandle::spawn_patch(
            self.state.mode,
            self.state.active_paths().to_vec(),
            out_dir.clone(),
            identity,
            self.state.options.clone(),
            CancelToken::default(),
        );
        self.state.begin_run(job.cancel_token(), out_dir);
        cx.notify();
        self.poll_job(job, cx);
    }

    pub(super) fn pick_output_dir(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Some(fh) = rfd::AsyncFileDialog::new().pick_folder().await {
                let _ = this.update(cx, |view, cx| {
                    view.state.output_dir = Some(fh.path().to_path_buf());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn replace_path_at(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.state.running || idx >= self.state.active_paths().len() {
            return;
        }
        let mode = self.state.mode;
        let old_path = self.state.active_paths()[idx].clone();
        cx.spawn(async move |this, cx| {
            let picked: Option<Vec<PathBuf>> = match mode {
                InputMode::Folders => rfd::AsyncFileDialog::new()
                    .set_directory(old_path.parent().unwrap_or(&old_path))
                    .pick_folder()
                    .await
                    .map(|fh| vec![fh.path().to_path_buf()]),
                InputMode::Files => {
                    if old_path.is_file() {
                        rfd::AsyncFileDialog::new()
                            .set_directory(old_path.parent().unwrap_or(&old_path))
                            .add_filter("Logic files", &["logic"])
                            .pick_file()
                            .await
                            .map(|fh| vec![fh.path().to_path_buf()])
                    } else {
                        rfd::AsyncFileDialog::new()
                            .set_directory(&old_path)
                            .pick_folder()
                            .await
                            .map(|fh| vec![fh.path().to_path_buf()])
                    }
                }
            };
            if let Some(paths) = picked {
                let _ = this.update(cx, |view, cx| {
                    for path in paths {
                        view.state.replace_path(idx, path);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl PatcherView {
    pub(super) fn render_mode_row(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let folders_active = self.state.mode == InputMode::Folders;
        let mut tags = Vec::new();
        if self.state.options.dry_run {
            tags.push("Dry run");
        }
        if self.state.options.in_place {
            tags.push("In-place");
        }
        if self.state.options.preserve_structure {
            tags.push("Keep layout");
        }
        let options_label = if tags.is_empty() {
            if self.patch_tab.options_open {
                "Options ▾".to_string()
            } else {
                "Options ▸".to_string()
            }
        } else if self.patch_tab.options_open {
            format!("Options ({}) ▾", tags.join(", "))
        } else {
            format!("Options ({}) ▸", tags.join(", "))
        };

        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().text_size(px(12.0)).child("Select Mode:"))
                    .child(self.render_radio_btn(
                        "Folders",
                        InputMode::Folders,
                        folders_active,
                        theme,
                        cx,
                    ))
                    .child(self.render_radio_btn(
                        "Files",
                        InputMode::Files,
                        !folders_active,
                        theme,
                        cx,
                    )),
            )
            .child(
                div()
                    .id("toggle-options-btn")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(if self.patch_tab.options_open {
                        theme.row_alt
                    } else {
                        theme.surface
                    })
                    .border_1()
                    .border_color(theme.border)
                    .hover(|s| s.bg(theme.row_alt))
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.patch_tab.options_open = !this.patch_tab.options_open;
                        cx.notify();
                    }))
                    .child(options_label),
            )
    }

    pub(super) fn render_options_panel(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let opts = &self.state.options;
        let t = self.patch_tab.options_anim.clamp(0.0, 1.0);
        let eased = if t < 0.5 {
            4.0 * t * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
        };
        let out_label = self
            .state
            .output_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Default (replaced_output/)".into());
        // Cap the overlay to the space between the mode row and the list
        // buttons at the current window height. At the minimum window size
        // the panel is shorter and scrolls internally; the content beneath
        // it (buttons, progress bar, log) never moves.
        let cap_px = (f32::from(self.tab_slot_h) - 86.0).clamp(72.0, 170.0);

        div()
            .id("options-panel")
            .absolute()
            .top(px(32.0))
            .left_0()
            .right_0()
            .flex_shrink_0()
            .max_h(px(eased * cap_px))
            .overflow_hidden()
            .opacity(eased)
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("options-panel-scroll")
                    .mt(px((eased - 1.0) * 10.0))
                    .max_h(px(cap_px))
                    .overflow_y_scroll()
                    .p(px(10.0))
                    // Morphs from a pill into a card as it opens.
                    .rounded(px(6.0 + (1.0 - eased) * 16.0))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .child(self.render_checkbox(
                                "Recursive",
                                "opt-recursive",
                                opts.recursive,
                                theme,
                                cx,
                                |s| s.options.recursive = !s.options.recursive,
                            ))
                            .child(self.render_checkbox(
                                "Follow symlinks",
                                "opt-symlinks",
                                opts.follow_symlinks,
                                theme,
                                cx,
                                |s| s.options.follow_symlinks = !s.options.follow_symlinks,
                            ))
                            .child(self.render_checkbox(
                                "Preserve structure",
                                "opt-structure",
                                opts.preserve_structure,
                                theme,
                                cx,
                                |s| s.options.preserve_structure = !s.options.preserve_structure,
                            ))
                            .child(self.render_checkbox(
                                "Dry run",
                                "opt-dry-run",
                                opts.dry_run,
                                theme,
                                cx,
                                |s| s.options.dry_run = !s.options.dry_run,
                            ))
                            .child(self.render_checkbox(
                                "First label only",
                                "opt-first-only",
                                opts.first_only,
                                theme,
                                cx,
                                |s| s.options.first_only = !s.options.first_only,
                            ))
                            .child(self.render_checkbox(
                                "In-place (.bak)",
                                "opt-in-place",
                                opts.in_place,
                                theme,
                                cx,
                                |s| s.options.in_place = !s.options.in_place,
                            ))
                            .child(self.render_checkbox(
                                "Parallel",
                                "opt-parallel",
                                opts.parallel,
                                theme,
                                cx,
                                |s| s.options.parallel = !s.options.parallel,
                            ))
                            .when(opts.parallel, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(12.0))
                                        .child("Jobs:")
                                        .child(
                                            div()
                                                .id("jobs-dec")
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .bg(theme.well)
                                                .border_1()
                                                .border_color(theme.border)
                                                .hover(|s| s.bg(theme.row_alt))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if !this.state.running {
                                                        this.state.options.jobs = this
                                                            .state
                                                            .options
                                                            .jobs
                                                            .saturating_sub(1)
                                                            .max(1);
                                                        cx.notify();
                                                    }
                                                }))
                                                .child("−"),
                                        )
                                        .child(format!("{}", opts.jobs))
                                        .child(
                                            div()
                                                .id("jobs-inc")
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .bg(theme.well)
                                                .border_1()
                                                .border_color(theme.border)
                                                .hover(|s| s.bg(theme.row_alt))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if !this.state.running {
                                                        this.state.options.jobs =
                                                            (this.state.options.jobs + 1).min(32);
                                                        cx.notify();
                                                    }
                                                }))
                                                .child("+"),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(12.0))
                            .child(div().text_color(theme.text_muted).child("Output:"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .px(px(8.0))
                                    .py(px(4.0))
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
                                "opt-out-browse",
                                theme,
                                cx,
                                |this, cx| this.pick_output_dir(cx),
                            ))
                            .when(self.state.output_dir.is_some(), |el| {
                                el.child(self.render_tool_btn(
                                    "Reset",
                                    "opt-out-reset",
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
                    ),
            )
    }

    pub(super) fn render_checkbox(
        &self,
        label: &'static str,
        id: &'static str,
        checked: bool,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut PatcherState) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.0))
            .py(px(2.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.state.running {
                    toggle(&mut this.state);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if checked { theme.accent } else { theme.border })
                    .bg(theme.well)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(checked, |el| {
                        el.child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(1.5))
                                .bg(theme.accent),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if checked {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                    .child(label),
            )
    }

    pub(super) fn render_radio_btn(
        &self,
        label: &'static str,
        mode: InputMode,
        active: bool,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(label)
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.state.running {
                    this.state.set_mode(mode);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .w(px(14.0))
                    .h(px(14.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(if active { theme.ok } else { theme.border })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(active, |el| {
                        el.child(div().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(theme.ok))
                    }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { theme.ok } else { theme.text })
                    .child(label),
            )
    }
}
