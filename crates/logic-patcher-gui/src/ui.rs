//! GPUI window view for `logic-patcher-gui`, with fluid animations,
//! curved window frame, 8-edge drag-resizing, blinking cursor, and full CLI parity.

use crate::state::{InputMode, LogEntry, LogKind, PatcherState, UpdateStatus};
use crate::theme::{AccentTheme, ThemeColors};
use crate::updater;
use crate::worker::{spawn_extract_job, spawn_patch_job};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use gpui::LinuxWindowBackground;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, ClipboardItem, Context, ExternalPaths, FocusHandle, Focusable,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render,
    ResizeEdge, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, TitlebarOptions,
    Window, WindowBounds, WindowDecorations, WindowOptions, div, px, relative, size,
};
use logic_patcher_core::{CancelToken, StudentIdentity};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveField {
    Name,
    Roll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Patch,
    InspectVerify,
    Extract,
}

impl ActiveTab {
    fn index(self) -> usize {
        match self {
            ActiveTab::Patch => 0,
            ActiveTab::InspectVerify => 1,
            ActiveTab::Extract => 2,
        }
    }
}

/// Root GPUI view holding the patcher state, animation targets, cursor blink, and overlays.
pub struct PatcherView {
    state: PatcherState,
    active_tab: ActiveTab,
    active_field: Option<ActiveField>,
    inspect_target: Option<PathBuf>,
    accent_theme: AccentTheme,
    cursor_visible: bool,
    menu_open: bool,
    theme_submenu_open: bool,
    options_open: bool,
    display_progress: f32,
    options_anim: f32,
    tab_anim: f32,
    log_scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
}

impl PatcherView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.active_field.is_some() && !view.state.running {
                            view.cursor_visible = !view.cursor_visible;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        })
        .detach();

        Self {
            state: PatcherState::default(),
            active_tab: ActiveTab::Patch,
            active_field: Some(ActiveField::Name),
            inspect_target: None,
            accent_theme: AccentTheme::default(),
            cursor_visible: true,
            menu_open: false,
            theme_submenu_open: false,
            options_open: false,
            display_progress: 0.0,
            options_anim: 0.0,
            tab_anim: 0.0,
            log_scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn focus_handle_for_init(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Advance frame-interpolated values and schedule the next animation frame if needed.
    fn step_animations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut animating = false;

        let target_progress = self.state.progress_fraction();
        let diff_p = target_progress - self.display_progress;
        if diff_p.abs() > 0.002 {
            self.display_progress += diff_p * 0.25;
            animating = true;
        } else {
            self.display_progress = target_progress;
        }

        const OPTIONS_STEP: f32 = 0.09;
        let target_opts = if self.options_open { 1.0 } else { 0.0 };
        let diff_o = target_opts - self.options_anim;
        if diff_o.abs() > OPTIONS_STEP {
            self.options_anim += diff_o.signum() * OPTIONS_STEP;
            animating = true;
        } else {
            self.options_anim = target_opts;
        }

        let target_tab = self.active_tab.index() as f32;
        let diff_t = target_tab - self.tab_anim;
        if diff_t.abs() > 0.005 {
            self.tab_anim += diff_t * 0.28;
            animating = true;
        } else {
            self.tab_anim = target_tab;
        }

        if animating {
            let entity = cx.entity().clone();
            window.on_next_frame(move |_window, app| {
                entity.update(app, |_this, cx| cx.notify());
            });
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            if self.menu_open {
                self.menu_open = false;
                cx.notify();
            }
            return;
        }

        if (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
            && event.keystroke.key.as_str() == "enter"
        {
            match self.active_tab {
                ActiveTab::Patch => self.start_run(cx),
                ActiveTab::InspectVerify => self.verify_selected_or_pick(cx),
                ActiveTab::Extract => self.start_extract_and_patch(cx),
            }
            return;
        }

        if self.state.running {
            return;
        }
        let Some(field) = self.active_field else {
            return;
        };

        let key = event.keystroke.key.as_str();
        match key {
            "tab" => {
                self.active_field = Some(match field {
                    ActiveField::Name => ActiveField::Roll,
                    ActiveField::Roll => ActiveField::Name,
                });
                self.cursor_visible = true;
                cx.notify();
            }
            "backspace" => {
                match field {
                    ActiveField::Name => {
                        self.state.name.pop();
                        self.state.name_invalid = false;
                    }
                    ActiveField::Roll => {
                        self.state.roll.pop();
                        self.state.roll_invalid = false;
                    }
                }
                self.cursor_visible = true;
                cx.notify();
            }
            _ => {
                if let Some(ch) = &event.keystroke.key_char
                    && !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.platform
                    && !ch.chars().all(char::is_control)
                {
                    match field {
                        ActiveField::Name => {
                            self.state.name.push_str(ch);
                            self.state.name_invalid = false;
                        }
                        ActiveField::Roll => {
                            self.state.roll.push_str(ch);
                            self.state.roll_invalid = false;
                        }
                    }
                    self.cursor_visible = true;
                    cx.notify();
                }
            }
        }
    }

    fn pick_paths(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        let picked = match self.state.mode {
            InputMode::Folders => rfd::FileDialog::new().pick_folders().unwrap_or_default(),
            InputMode::Files => rfd::FileDialog::new()
                .add_filter("Logic files", &["logic"])
                .pick_files()
                .unwrap_or_default(),
        };
        if self.state.add_paths(picked) > 0 {
            cx.notify();
        }
    }

    fn poll_worker_events(
        &mut self,
        rx: Receiver<logic_patcher_core::Event>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let mut done = false;
                let mut updated = false;
                while let Ok(event) = rx.try_recv() {
                    updated = true;
                    let is_finished = matches!(event, logic_patcher_core::Event::Finished { .. });
                    let _ = this.update(cx, |view, cx| {
                        view.state.apply_event(&event);
                        view.log_scroll_handle.scroll_to_bottom();
                        cx.notify();
                    });
                    if is_finished {
                        done = true;
                    }
                }
                if done {
                    break;
                }
                if !updated {
                    let still_running = this
                        .read_with(cx, |view, _| view.state.running)
                        .unwrap_or(false);
                    if !still_running {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn start_run(&mut self, cx: &mut Context<Self>) {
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
                self.state.status_text = format!("Error: {msg}");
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

        let cancel = CancelToken::default();
        self.display_progress = 0.0;
        self.state.begin_run(cancel.clone(), out_dir.clone());
        let rx = spawn_patch_job(
            self.state.mode,
            self.state.active_paths().to_vec(),
            out_dir,
            identity,
            self.state.options.clone(),
            cancel,
        );
        cx.notify();
        self.poll_worker_events(rx, cx);
    }

    fn start_extract_and_patch(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        if self.state.running {
            return;
        }
        self.state.name_invalid = self.state.name.trim().is_empty();
        self.state.roll_invalid = self.state.roll.trim().is_empty();
        if self.state.name_invalid || self.state.roll_invalid {
            self.state.logs.push(LogEntry {
                kind: LogKind::Error,
                text: "ERROR: enter Full Name and Roll Number before extracting assets.".into(),
            });
            self.state.status_text = "Extract requires Full Name and Roll Number.".into();
            cx.notify();
            return;
        }

        let identity =
            StudentIdentity::new(self.state.name.trim().into(), self.state.roll.trim().into());
        if let Err(err) = identity.validate() {
            self.state.logs.push(LogEntry {
                kind: LogKind::Error,
                text: format!("ERROR: {err}"),
            });
            self.state.status_text = format!("Extract failed: {err}");
            cx.notify();
            return;
        }

        let target_dir = if let Some(dir) = &self.state.output_dir {
            dir.clone()
        } else if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            dir.join("logic-patcher-assets")
        } else {
            return;
        };

        let cancel = CancelToken::default();
        self.display_progress = 0.0;
        self.state.begin_run(cancel.clone(), target_dir.clone());
        self.state.logs.push(LogEntry {
            kind: LogKind::Header,
            text: format!(
                "── Extracting & patching assets to {}",
                target_dir.display()
            ),
        });
        let rx = spawn_extract_job(target_dir, identity, self.state.options.clone(), cancel);
        cx.notify();
        self.poll_worker_events(rx, cx);
    }

    fn pick_output_dir(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.state.output_dir = Some(dir);
            cx.notify();
        }
    }

    fn selected_or_pick_logic_file(&self) -> Option<PathBuf> {
        if let Some(target) = &self.inspect_target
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
        rfd::FileDialog::new()
            .add_filter("Logic files", &["logic"])
            .pick_file()
    }

    fn pick_inspect_target(&mut self, cx: &mut Context<Self>) {
        if self.state.running {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Logic files", &["logic"])
            .pick_file()
        {
            self.inspect_target = Some(path.clone());
            self.state.inspect_file(&path);
            self.log_scroll_handle.scroll_to_bottom();
            cx.notify();
        }
    }

    fn inspect_selected_or_pick(&mut self, cx: &mut Context<Self>) {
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

    fn verify_selected_or_pick(&mut self, cx: &mut Context<Self>) {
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

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.menu_open = false;
        if matches!(self.state.update_status, UpdateStatus::Checking) {
            return;
        }
        self.state.update_status = UpdateStatus::Checking;
        self.state.status_text = "Checking for updates…".into();
        cx.notify();

        let current_version = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { updater::check_for_updates(&current_version) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.state.status_text = match &status {
                    UpdateStatus::UpToDate => "You're up to date.".into(),
                    UpdateStatus::Available { version, .. } => {
                        format!("Update available: {version}")
                    }
                    UpdateStatus::Failed(_) => "Update check failed.".into(),
                    _ => "Ready".into(),
                };
                view.state.update_status = status;
                cx.notify();
            });
        })
        .detach();
    }
}

impl Focusable for PatcherView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PatcherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.step_animations(window, cx);
        let theme = ThemeColors::from_appearance(window.appearance(), self.accent_theme);

        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(theme.window_bg)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .child(self.render_titlebar(theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .rounded_b(px(12.0))
                    .flex()
                    .flex_col()
                    .p(px(14.0))
                    .gap(px(8.0))
                    .overflow_hidden()
                    .child(self.render_update_banner(theme, cx))
                    .child(self.render_task_tabs(theme, cx))
                    .child(self.render_identity_box(theme, cx))
                    .when(self.active_tab == ActiveTab::Patch, |el| {
                        el.child(self.render_mode_row(theme, cx))
                            .when(self.options_anim > 0.01, |el| {
                                el.child(self.render_options_panel(theme, cx))
                            })
                            .child(self.render_path_list(theme, cx))
                            .child(self.render_list_buttons(theme, cx))
                            .child(self.render_progress_bar(theme))
                    })
                    .when(self.active_tab == ActiveTab::InspectVerify, |el| {
                        el.child(self.render_inspect_tab(theme, cx))
                    })
                    .when(self.active_tab == ActiveTab::Extract, |el| {
                        el.child(self.render_extract_tab(theme, cx))
                            .child(self.render_progress_bar(theme))
                    })
                    .child(self.render_log_header(theme, cx))
                    .child(self.render_log_view(theme))
                    .child(self.render_footer(theme, cx)),
            )
            .children(render_resize_handles())
            .when(self.menu_open, |el| {
                el.child(self.render_menu_dropdown(theme, cx))
            })
    }
}

/// Invisible edge & corner hitboxes enabling drag-resizing on Wayland, X11, Windows, and macOS.
fn render_resize_handles() -> Vec<gpui::AnyElement> {
    let edge = px(5.0);
    let corner = px(10.0);

    vec![
        div()
            .id("resize-top")
            .absolute()
            .top_0()
            .left(corner)
            .right(corner)
            .h(edge)
            .cursor_n_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Top);
            })
            .into_any_element(),
        div()
            .id("resize-bottom")
            .absolute()
            .bottom_0()
            .left(corner)
            .right(corner)
            .h(edge)
            .cursor_s_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Bottom);
            })
            .into_any_element(),
        div()
            .id("resize-left")
            .absolute()
            .left_0()
            .top(corner)
            .bottom(corner)
            .w(edge)
            .cursor_w_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Left);
            })
            .into_any_element(),
        div()
            .id("resize-right")
            .absolute()
            .right_0()
            .top(corner)
            .bottom(corner)
            .w(edge)
            .cursor_e_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::Right);
            })
            .into_any_element(),
        div()
            .id("resize-top-left")
            .absolute()
            .top_0()
            .left_0()
            .w(corner)
            .h(corner)
            .cursor_nw_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::TopLeft);
            })
            .into_any_element(),
        div()
            .id("resize-top-right")
            .absolute()
            .top_0()
            .right_0()
            .w(corner)
            .h(corner)
            .cursor_ne_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::TopRight);
            })
            .into_any_element(),
        div()
            .id("resize-bottom-left")
            .absolute()
            .bottom_0()
            .left_0()
            .w(corner)
            .h(corner)
            .cursor_sw_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::BottomLeft);
            })
            .into_any_element(),
        div()
            .id("resize-bottom-right")
            .absolute()
            .bottom_0()
            .right_0()
            .w(corner)
            .h(corner)
            .cursor_se_resize()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(ResizeEdge::BottomRight);
            })
            .into_any_element(),
    ]
}

impl PatcherView {
    /// Custom draggable titlebar with hamburger menu and Minimize / Maximize / Close controls.
    fn render_titlebar(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(13.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu_open = !this.menu_open;
                                cx.notify();
                            }))
                            .child("☰"),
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
                    .gap(px(2.0))
                    .child(
                        div()
                            .id("win-minimize")
                            .w(px(30.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(13.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.minimize_window();
                            })
                            .child("−"),
                    )
                    .child(
                        div()
                            .id("win-maximize")
                            .w(px(30.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.zoom_window();
                            })
                            .child("□"),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(30.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(14.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.remove_window();
                            })
                            .child("×"),
                    ),
            )
    }

    fn render_menu_dropdown(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("menu-backdrop")
            .absolute()
            .inset_0()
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
                    .top(px(38.0))
                    .left(px(10.0))
                    .w(px(210.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .id("menu-extract")
                            .px(px(12.0))
                            .py(px(7.0))
                            .text_size(px(12.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .cursor_pointer()
                            .on_click(
                                cx.listener(|this, _, _, cx| this.start_extract_and_patch(cx)),
                            )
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
                            .on_click(
                                cx.listener(|this, _, _, cx| this.inspect_selected_or_pick(cx)),
                            )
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
                            .on_click(
                                cx.listener(|this, _, _, cx| this.verify_selected_or_pick(cx)),
                            )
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu_open = false;
                                this.theme_submenu_open = false;
                                open_about_window(this.accent_theme, cx);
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
            )
            .when(self.theme_submenu_open, |el| {
                el.child(
                    div()
                        .id("theme-submenu")
                        .absolute()
                        .top(px(134.0))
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

    fn render_update_banner(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_identity_box(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(self.render_form_row(
                "Full Name",
                &self.state.name,
                "e.g. Rahul Tudu",
                ActiveField::Name,
                self.state.name_invalid,
                theme,
                cx,
            ))
            .child(self.render_form_row(
                "Roll Number",
                &self.state.roll,
                "e.g. BT24CS001",
                ActiveField::Roll,
                self.state.roll_invalid,
                theme,
                cx,
            ))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_form_row(
        &self,
        label: &'static str,
        value: &str,
        placeholder: &'static str,
        field: ActiveField,
        invalid: bool,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.active_field == Some(field);
        let show_cursor = is_active && self.cursor_visible && !self.state.running;
        let border_color = if invalid {
            theme.danger
        } else if is_active {
            theme.accent
        } else {
            theme.border
        };

        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(90.0))
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .text_color(theme.text)
                    .child(label),
            )
            .child(
                div()
                    .id(label)
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(4.0))
                    .bg(theme.well)
                    .border_1()
                    .border_color(border_color)
                    .flex()
                    .items_center()
                    .text_size(px(13.0))
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.active_field = Some(field);
                            this.cursor_visible = true;
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }),
                    )
                    .when(value.is_empty(), |el| {
                        el.child(div().w(px(1.5)).h(px(15.0)).bg(if show_cursor {
                            theme.accent
                        } else {
                            gpui::rgba(0x00000000)
                        }))
                        .child(
                            div()
                                .text_color(theme.text_muted)
                                .child(SharedString::from(placeholder)),
                        )
                    })
                    .when(!value.is_empty(), |el| {
                        el.child(
                            div()
                                .text_color(theme.text)
                                .child(SharedString::from(value.to_string())),
                        )
                        .child(div().w(px(1.5)).h(px(15.0)).bg(if show_cursor {
                            theme.accent
                        } else {
                            gpui::rgba(0x00000000)
                        }))
                    }),
            )
    }

    fn render_task_tabs(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_tab_btn(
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
                if !this.state.running {
                    this.active_tab = tab;
                    cx.notify();
                }
            }))
            .child(label)
    }

    fn render_inspect_tab(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let file_label = self
            .inspect_target
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Drop a .logic file here, or click Choose File…".into());

        div()
            .flex_shrink_0()
            .p(px(12.0))
            .rounded(px(6.0))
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
                    .rounded(px(6.0))
                    .bg(theme.well)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .text_color(if self.inspect_target.is_some() {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                    .overflow_hidden()
                    .child(file_label),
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

    fn render_extract_tab(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let out_label = self
            .state
            .output_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Ask where to save (creates logic-patcher-assets/)".into());

        div()
            .flex_shrink_0()
            .p(px(12.0))
            .rounded(px(6.0))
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

    fn render_mode_row(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .hover(|s| s.bg(theme.row_alt))
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.options_open = !this.options_open;
                        cx.notify();
                    }))
                    .child(options_label),
            )
    }

    fn render_options_panel(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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

        div()
            .flex_shrink_0()
            .max_h(px(eased * 130.0))
            .overflow_hidden()
            .opacity(eased)
            .child(
                div()
                    .mt(px((eased - 1.0) * 10.0))
                    .p(px(10.0))
                    .rounded(px(6.0))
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

    fn render_checkbox(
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

    fn render_radio_btn(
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

    fn render_path_list(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = match self.state.mode {
            InputMode::Folders => "Drop folders here",
            InputMode::Files => "Drop .logic files or folders here",
        };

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
            .min_h(px(44.0))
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
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(theme.text_muted)
                        .child(hint)
                        .into_any_element(),
                ]
            } else {
                self.state
                    .active_paths()
                    .iter()
                    .enumerate()
                    .map(|(idx, path)| {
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.state.running {
                                    this.state.toggle_selected(idx);
                                    cx.notify();
                                }
                            }))
                            .child(path.display().to_string())
                            .into_any_element()
                    })
                    .collect()
            })
    }

    fn render_list_buttons(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_tool_btn(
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

    fn render_progress_bar(&self, theme: ThemeColors) -> impl IntoElement {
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

    fn render_log_header(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.0)).child("Output Log"))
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
                                this.state.status_text = "Log copied to clipboard.".into();
                                cx.notify();
                            }))
                            .child("Copy"),
                    ),
            )
    }

    fn render_log_view(&self, theme: ThemeColors) -> impl IntoElement {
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
                    .children(self.state.logs.iter().map(|entry| {
                        div()
                            .flex_shrink_0()
                            .text_size(px(12.0))
                            .text_color(theme.log_color(entry.kind))
                            .child(entry.text.clone())
                    })),
            )
            .when(show_scrollbar, |el| {
                el.child(
                    div()
                        .w(px(8.0))
                        .h_full()
                        .py(px(4.0))
                        .px(px(2.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(3.0))
                                .bg(theme.surface)
                                .child(
                                    div()
                                        .absolute()
                                        .top(relative(top_frac))
                                        .h(relative(thumb_frac))
                                        .w_full()
                                        .rounded(px(3.0))
                                        .bg(theme.text_muted),
                                ),
                        ),
                )
            })
    }

    fn render_footer(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.state.running;
        let show_open_output = !running && self.state.last_output_dir.is_some();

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
                    .child(self.state.status_text.clone()),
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
                            .px(px(18.0))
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
                                        ActiveTab::Extract => this.start_extract_and_patch(cx),
                                    }
                                }
                            }))
                            .child(if running {
                                "Cancel"
                            } else {
                                match self.active_tab {
                                    ActiveTab::Patch => {
                                        if self.state.options.dry_run {
                                            "Dry Run"
                                        } else {
                                            "Patch Files"
                                        }
                                    }
                                    ActiveTab::InspectVerify => "Verify File",
                                    ActiveTab::Extract => "Extract & Patch",
                                }
                            }),
                    ),
            )
    }
}

/// Minimal, draggable About window in classic patcher style.
struct AboutView {
    accent_theme: AccentTheme,
    focus_handle: FocusHandle,
}

impl AboutView {
    fn new(accent_theme: AccentTheme, cx: &mut Context<Self>) -> Self {
        Self {
            accent_theme,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for AboutView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeColors::from_appearance(window.appearance(), self.accent_theme);

        div()
            .id("about-root")
            .track_focus(&self.focus_handle)
            .on_key_down(|event, window, _| {
                if event.keystroke.key.as_str() == "escape" {
                    window.remove_window();
                }
            })
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(theme.window_bg)
            .text_color(theme.text)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("about-titlebar")
                    .h(px(32.0))
                    .flex_shrink_0()
                    .rounded_t(px(12.0))
                    .px(px(12.0))
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("about-drag-spacer")
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.start_window_move();
                            })
                            .child("About Logic Patcher"),
                    )
                    .child(
                        div()
                            .id("about-win-close")
                            .w(px(26.0))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(13.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window())
                            .child("×"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .rounded_b(px(12.0))
                    .px(px(24.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("Logic Patcher  v{}", env!("CARGO_PKG_VERSION"))),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(theme.text_muted)
                                    .child("Binary .logic identity patcher — touches only TC_STRING."),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .child("by Rahul Tudu"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(14.0))
                                    .text_size(px(12.0))
                                    .child(
                                        div()
                                            .id("about-gh-link")
                                            .text_color(theme.accent)
                                            .cursor_pointer()
                                            .on_click(|_, _, _| {
                                                let _ = open::that("https://github.com/jack-thesparrow");
                                            })
                                            .child("github.com/jack-thesparrow"),
                                    )
                                    .child(
                                        div()
                                            .id("about-rel-link")
                                            .text_color(theme.accent)
                                            .cursor_pointer()
                                            .on_click(|_, _, _| {
                                                let _ = open::that(
                                                    "https://github.com/jack-thesparrow/logic-patcher/releases",
                                                );
                                            })
                                            .child("Releases"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("about-close-btn")
                            .w(px(90.0))
                            .py(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .bg(theme.surface)
                            .border_1()
                            .border_color(theme.border)
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(12.0))
                            .cursor_pointer()
                            .on_click(|_, window, _| window.remove_window())
                            .child("Close"),
                    ),
            )
    }
}

fn open_about_window(accent_theme: AccentTheme, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(400.0), px(225.0)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("About Logic Patcher".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("logic-patcher".into()),
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            linux_window_background: LinuxWindowBackground::Transparent,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| AboutView::new(accent_theme, cx));
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            view
        },
    );
}
