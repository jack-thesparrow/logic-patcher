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
                .when(self.options_anim > 0.01, |el| {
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
                                    this.options_open = false;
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

    pub(super) fn render_inspect_tab(
        &self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
        fade: f32,
    ) -> impl IntoElement {
        let file_label = self
            .inspect_target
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
                            this.inspect_target = Some(path.clone());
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
                    .when(self.inspect_target.is_none(), |el| el.border_dashed())
                    .text_size(px(12.0))
                    .text_color(if self.inspect_target.is_some() {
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
            if self.options_open {
                "Options ▾".to_string()
            } else {
                "Options ▸".to_string()
            }
        } else if self.options_open {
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
                    .bg(if self.options_open {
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
                        this.options_open = !this.options_open;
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
        let t = self.options_anim.clamp(0.0, 1.0);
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
