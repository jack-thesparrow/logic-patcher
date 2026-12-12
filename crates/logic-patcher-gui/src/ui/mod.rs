//! GPUI window view for `logic-patcher-gui`, with fluid animations,
//! curved window frame, 8-edge drag-resizing, blinking cursor, and full CLI parity.
//!
//! Screen/panel rendering lives in submodules (`titlebar`, `identity`,
//! `tabs`, `log`, `footer`, `about`); this module is the root
//! composition: the `PatcherView` struct, keyboard handling, and
//! rendering orchestration. Pure logic elsewhere: text editing
//! (`text_edit`), frame math (`animation`), job lifecycle
//! (`crate::jobs`), secondary windows (`windows`).

use crate::jobs::JobHandle;
pub(crate) use crate::state::{
    InputMode, LogEntry, LogKind, PatcherState, StatusKind, UpdateStatus,
};
pub(crate) use crate::theme::{AccentTheme, ThemeColors};
pub(crate) use crate::updater;
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) use gpui::LinuxWindowBackground;
pub(crate) use gpui::prelude::FluentBuilder;
pub(crate) use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context, ExternalPaths, FocusHandle,
    Focusable, FontFallbacks, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Render, ResizeEdge, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, TextRun, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, px, relative, size,
};

pub(crate) use logic_patcher_core::{CancelToken, StudentIdentity};
pub(crate) use std::path::PathBuf;
pub(crate) use std::time::Duration;
pub(crate) use unicode_segmentation::UnicodeSegmentation;

mod about;
mod animation;
mod extract_tab;
mod footer;
mod identity;
mod inspect_tab;
mod log;
mod tabs;
mod text_edit;
mod titlebar;
mod windows;

use animation::{ease_in_out_cubic, ease_out_cubic, smoothstep};
use text_edit::{
    ActiveField, TextEditState, contains_emoji, display_grapheme, emoji_run_elements,
    grapheme_byte_offset, grapheme_count, is_emoji_grapheme, sanitize_paste, word_backward,
    word_forward, wrap_tokens,
};
pub(crate) use windows::install_main_close_observer;
use windows::{open_about_window_for, open_pirate_window_for};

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
    text: TextEditState,
    inspect_target: Option<PathBuf>,
    accent_theme: AccentTheme,
    menu_open: bool,
    menu_anim: f32,
    theme_submenu_open: bool,
    options_open: bool,
    display_progress: f32,
    options_anim: f32,
    tab_anim: f32,
    prev_tab: Option<ActiveTab>,
    tab_trans_start: std::time::Instant,
    scrollbar_dragging: bool,
    scrollbar_grab_dy: Pixels,
    scrollbar_track: Option<Bounds<Pixels>>,
    tab_slot_h: Pixels,
    footer_label: String,
    footer_prev_label: Option<String>,
    footer_trans_start: std::time::Instant,
    path_hint_label: String,
    path_hint_prev: Option<String>,
    path_hint_trans_start: std::time::Instant,
    last_frame: std::time::Instant,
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
                        if view.text.active_field.is_some() && !view.state.running {
                            view.text.cursor_visible = !view.text.cursor_visible;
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
            text: TextEditState::default(),
            inspect_target: None,
            accent_theme: AccentTheme::default(),
            menu_open: false,
            menu_anim: 0.0,
            theme_submenu_open: false,
            options_open: false,
            display_progress: 0.0,
            options_anim: 0.0,
            tab_anim: 0.0,
            prev_tab: None,
            tab_trans_start: std::time::Instant::now(),
            scrollbar_dragging: false,
            scrollbar_grab_dy: px(0.0),
            scrollbar_track: None,
            tab_slot_h: px(240.0),
            footer_label: "Patch Files".into(),
            footer_prev_label: None,
            footer_trans_start: std::time::Instant::now(),
            path_hint_label: "Drop folders here".into(),
            path_hint_prev: None,
            path_hint_trans_start: std::time::Instant::now(),
            last_frame: std::time::Instant::now(),
            log_scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn focus_handle_for_init(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Advance frame-interpolated values and schedule the next animation frame if needed.
    /// Uses exponential damping against elapsed wall-clock time so morphs are
    /// smooth and frame-rate independent (no fixed per-frame steps).
    fn step_animations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.05);
        self.last_frame = now;

        let mut animating = false;

        let (v, a) = animation::approach(
            self.display_progress,
            self.state.progress_fraction(),
            9.0,
            0.002,
            dt,
        );
        self.display_progress = v;
        animating |= a;

        let (v, a) = animation::approach(
            self.options_anim,
            if self.options_open { 1.0 } else { 0.0 },
            13.0,
            0.004,
            dt,
        );
        self.options_anim = v;
        animating |= a;

        let (v, a) = animation::approach(
            self.tab_anim,
            self.active_tab.index() as f32,
            13.0,
            0.002,
            dt,
        );
        self.tab_anim = v;
        animating |= a;

        let (v, a) = animation::approach(
            self.menu_anim,
            if self.menu_open { 1.0 } else { 0.0 },
            13.0,
            0.004,
            dt,
        );
        self.menu_anim = v;
        animating |= a;

        // Tab content crossfade is timed (see render), but it still needs
        // frames scheduled while it runs.
        if self.prev_tab.is_some() && self.tab_trans_start.elapsed() < Duration::from_millis(240) {
            animating = true;
        }

        if self.footer_prev_label.is_some()
            && self.footer_trans_start.elapsed() < Duration::from_millis(220)
        {
            animating = true;
        }

        if self.path_hint_prev.is_some()
            && self.path_hint_trans_start.elapsed() < Duration::from_millis(220)
        {
            animating = true;
        }

        if animating {
            let entity = cx.entity().clone();
            window.on_next_frame(move |_window, app| {
                entity.update(app, |_this, cx| cx.notify());
            });
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            if self.menu_open {
                self.menu_open = false;
                self.theme_submenu_open = false;
                cx.notify();
            } else if self.options_open {
                self.options_open = false;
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

        if (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
            && event.keystroke.modifiers.shift
            && event.keystroke.key.as_str() == "p"
        {
            // Hidden shortcut (no visible affordance anywhere): opens the
            // standalone Pirate window directly — the About window is
            // skipped entirely on this path.
            open_pirate_window_for(self.accent_theme, window, cx);
            return;
        }

        if self.state.running {
            return;
        }
        let Some(field) = self.text.active_field else {
            return;
        };

        let control = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        let shift = event.keystroke.modifiers.shift;
        let key = event.keystroke.key.as_str();

        if control {
            match key {
                "a" => self.select_all(field),
                "c" => self.copy_selection(field, cx),
                "x" => self.cut_selection(field, cx),
                "v" => self.paste(field, cx),
                "backspace" => self.delete_word_backward(field),
                "delete" => self.delete_word_forward(field),
                "left" => self.move_cursor(
                    field,
                    word_backward(self.text(field), self.text.cursor_pos),
                    false,
                ),
                "right" => self.move_cursor(
                    field,
                    word_forward(self.text(field), self.text.cursor_pos),
                    false,
                ),
                _ => return,
            }
            self.text.cursor_visible = true;
            cx.notify();
            return;
        }

        match key {
            "tab" => {
                self.text.active_field = Some(match field {
                    ActiveField::Name => ActiveField::Roll,
                    ActiveField::Roll => ActiveField::Name,
                });
                self.text.cursor_pos = 0;
                self.text.selection_start = None;
            }
            "backspace" => self.backspace(field),
            "delete" => self.delete_forward(field),
            "left" => self.move_cursor(field, self.text.cursor_pos.saturating_sub(1), shift),
            "right" => self.move_cursor(
                field,
                (self.text.cursor_pos + 1).min(grapheme_count(self.text(field))),
                shift,
            ),
            "home" => self.move_cursor(field, 0, false),
            "end" => self.move_cursor(field, grapheme_count(self.text(field)), false),
            _ => {
                if let Some(text) = &event.keystroke.key_char
                    && !text.chars().all(char::is_control)
                {
                    self.replace_selection(field, text);
                } else {
                    return;
                }
            }
        }
        self.text.cursor_visible = true;
        cx.notify();
    }

    fn text(&self, field: ActiveField) -> &str {
        match field {
            ActiveField::Name => &self.state.name,
            ActiveField::Roll => &self.state.roll,
        }
    }

    fn field_index(field: ActiveField) -> usize {
        field.index()
    }

    // Thin GPUI-facing wrappers over `text_edit::TextEditState` (pure
    // cursor/selection/edit logic lives there, headless-tested).

    fn cursor_for_pointer(&self, field: ActiveField, pointer_x: Pixels) -> usize {
        self.text
            .cursor_for_pointer(field, grapheme_count(self.text(field)), pointer_x)
    }

    fn selected_range(&self, field: ActiveField) -> Option<std::ops::Range<usize>> {
        self.text.selected_range(self.text(field))
    }

    fn move_cursor(&mut self, field: ActiveField, position: usize, extend: bool) {
        match field {
            ActiveField::Name => {
                let value = &self.state.name;
                self.text.move_cursor(value, position, extend);
            }
            ActiveField::Roll => {
                let value = &self.state.roll;
                self.text.move_cursor(value, position, extend);
            }
        }
    }

    fn replace_selection(&mut self, field: ActiveField, replacement: &str) {
        match field {
            ActiveField::Name => {
                self.text
                    .replace_selection(&mut self.state.name, replacement);
                self.state.name_invalid = false;
            }
            ActiveField::Roll => {
                self.text
                    .replace_selection(&mut self.state.roll, replacement);
                self.state.roll_invalid = false;
            }
        }
    }

    fn delete_range(&mut self, field: ActiveField, range: std::ops::Range<usize>) {
        match field {
            ActiveField::Name => self.text.delete_range(&mut self.state.name, range),
            ActiveField::Roll => self.text.delete_range(&mut self.state.roll, range),
        }
    }

    fn backspace(&mut self, field: ActiveField) {
        match field {
            ActiveField::Name => self.text.backspace(&mut self.state.name),
            ActiveField::Roll => self.text.backspace(&mut self.state.roll),
        }
    }

    fn delete_forward(&mut self, field: ActiveField) {
        match field {
            ActiveField::Name => self.text.delete_forward(&mut self.state.name),
            ActiveField::Roll => self.text.delete_forward(&mut self.state.roll),
        }
    }

    fn delete_word_backward(&mut self, field: ActiveField) {
        match field {
            ActiveField::Name => self.text.delete_word_backward(&mut self.state.name),
            ActiveField::Roll => self.text.delete_word_backward(&mut self.state.roll),
        }
    }

    fn delete_word_forward(&mut self, field: ActiveField) {
        match field {
            ActiveField::Name => self.text.delete_word_forward(&mut self.state.name),
            ActiveField::Roll => self.text.delete_word_forward(&mut self.state.roll),
        }
    }

    fn select_all(&mut self, field: ActiveField) {
        match field {
            ActiveField::Name => {
                let value = &self.state.name;
                self.text.select_all(value);
            }
            ActiveField::Roll => {
                let value = &self.state.roll;
                self.text.select_all(value);
            }
        }
    }

    fn copy_selection(&self, field: ActiveField, cx: &mut Context<Self>) {
        if let Some(range) = self.selected_range(field) {
            let start = grapheme_byte_offset(self.text(field), range.start);
            let end = grapheme_byte_offset(self.text(field), range.end);
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.text(field)[start..end].to_owned(),
            ));
        }
    }

    fn cut_selection(&mut self, field: ActiveField, cx: &mut Context<Self>) {
        self.copy_selection(field, cx);
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        }
    }

    fn paste(&mut self, field: ActiveField, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            // Single-line fields: folds pasted new-lines/tabs into spaces.
            let sanitized = sanitize_paste(&text);
            self.replace_selection(field, &sanitized);
        }
    }

    fn pick_paths(&mut self, cx: &mut Context<Self>) {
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
    fn poll_job(&mut self, mut job: JobHandle, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let step = job.poll();
                let updated = !step.events.is_empty();
                let done = step.finished;
                for event in &step.events {
                    let _ = this.update(cx, |view, cx| {
                        view.state.apply_event(event);
                        view.log_scroll_handle.scroll_to_bottom();
                        cx.notify();
                    });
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
            self.state.set_status(
                StatusKind::InvalidInput,
                "Extract requires Full Name and Roll Number.",
            );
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
            self.state
                .set_status(StatusKind::Error, format!("Extract failed: {err}"));
            cx.notify();
            return;
        }

        if self.state.output_dir.is_some() {
            let target_dir = self.state.output_dir.clone().unwrap();
            self.display_progress = 0.0;
            let job = JobHandle::spawn_extract(
                target_dir.clone(),
                identity,
                self.state.options.clone(),
                CancelToken::default(),
            );
            self.state.begin_run(job.cancel_token(), target_dir.clone());
            self.state.logs.push(LogEntry {
                kind: LogKind::Header,
                text: format!(
                    "── Extracting & patching assets to {}",
                    target_dir.display()
                ),
            });
            cx.notify();
            self.poll_job(job, cx);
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

    fn pick_output_dir(&mut self, cx: &mut Context<Self>) {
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
        None
    }

    fn pick_inspect_target(&mut self, cx: &mut Context<Self>) {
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
                    view.inspect_target = Some(path.clone());
                    view.state.inspect_file(&path);
                    view.log_scroll_handle.scroll_to_bottom();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn replace_path_at(&mut self, idx: usize, cx: &mut Context<Self>) {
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
        self.state
            .set_status(StatusKind::Info, "Checking for updates…");
        cx.notify();

        let current_version = env!("CARGO_PKG_VERSION").to_string();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { updater::check_for_updates(&current_version) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let (kind, text) = match &status {
                    UpdateStatus::UpToDate => (StatusKind::Info, "You're up to date.".to_owned()),
                    UpdateStatus::Available { version, .. } => {
                        (StatusKind::Info, format!("Update available: {version}"))
                    }
                    UpdateStatus::Failed(_) => {
                        (StatusKind::Error, "Update check failed.".to_owned())
                    }
                    _ => (StatusKind::Ready, "Ready".to_owned()),
                };
                view.state.set_status(kind, text);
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
        let maximized = window.is_maximized();

        // Measure a real space advance once (the font never changes at
        // runtime). A whitespace-only text run collapses to zero width in
        // layout, so space graphemes are rendered as fixed-width blocks of
        // this width instead of glyphs. Measuring once keeps per-frame
        // render cost down, which matters during window drag-resize.
        if !self.text.space_measured {
            let measured_space = window
                .text_system()
                .layout_line(
                    "\u{a0}",
                    px(13.0),
                    &[TextRun {
                        len: "\u{a0}".len(),
                        font: text_input_font(),
                        // Color is irrelevant for measuring the space advance.
                        color: gpui::black(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                        letter_spacing: None,
                    }],
                )
                .width;
            self.text.space_width = if measured_space > px(0.5) {
                measured_space
            } else {
                px(4.0)
            };
            self.text.space_measured = true;
        }

        // Timed tab crossfade: fixed 240ms ease-in-out, like modern UIs.
        // The outgoing panel stays mounted underneath (absolute) while the
        // incoming one fades/rises in, inside a layout-stable slot so the
        // log area below never jumps between tabs.
        let trans_e = if let Some(prev) = self.prev_tab {
            if prev == self.active_tab {
                self.prev_tab = None;
                1.0
            } else {
                let p = (self.tab_trans_start.elapsed().as_secs_f32() / 0.240).clamp(0.0, 1.0);
                if p >= 1.0 {
                    self.prev_tab = None;
                }
                ease_in_out_cubic(p)
            }
        } else {
            1.0
        };
        let prev_tab = self.prev_tab.filter(|prev| *prev != self.active_tab);

        div()
            .id("root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            // Clicking anywhere outside the open Options panel (or its
            // toggle, which stops propagation) closes it. The panel itself
            // stops propagation, so interacting with it never closes it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.options_open {
                        this.options_open = false;
                        cx.notify();
                    }
                }),
            )
            // Scrollbar thumb dragging is handled at the root: mouse-move
            // events bubble here from anywhere in the window, so the drag
            // keeps tracking even when the pointer leaves the thin thumb.
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.scrollbar_dragging {
                    this.apply_scrollbar_drag(event.position.y);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.scrollbar_dragging {
                        this.scrollbar_dragging = false;
                        cx.notify();
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(theme.window_bg)
            .text_color(theme.text)
            .font(text_input_font())
            .border_1()
            .border_color(theme.border)
            .child(self.render_titlebar(theme, maximized, cx))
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
                    .child(
                        // Layout-stable tab slot: always flex_1 with the same
                        // height on every tab, so the log below never resizes
                        // or jumps when switching Patch/Inspect/Extract.
                        div()
                            .id("tab-slot")
                            .relative()
                            .flex_1()
                            // Slot gets a larger share than the log so the
                            // Patch column (incl. options panel) fits at the
                            // minimum window size.
                            .flex_grow(1.5)
                            .min_h(px(0.0))
                            .flex()
                            .flex_col()
                            // Nothing inside the slot may ever paint over
                            // the log below it at small window heights.
                            .overflow_hidden()
                            .on_prepaint(cx.listener(
                                |this, event: &gpui::InteractivityPrepaint, _, _| {
                                    this.tab_slot_h = event.bounds.size.height;
                                },
                            ))
                            .when(prev_tab.is_some(), |el| {
                                el.child(self.render_tab_content(
                                    prev_tab.unwrap(),
                                    theme,
                                    cx,
                                    1.0 - trans_e,
                                    -4.0 * trans_e,
                                    true,
                                ))
                            })
                            .child(self.render_tab_content(
                                self.active_tab,
                                theme,
                                cx,
                                trans_e,
                                (1.0 - trans_e) * 8.0,
                                false,
                            )),
                    )
                    .child(self.render_log_header(theme, cx))
                    .child(self.render_log_view(theme, cx))
                    .child(self.render_footer(theme, window, cx)),
            )
            .children(render_resize_handles())
            .when(self.menu_anim > 0.01, |el| {
                el.child(self.render_menu_dropdown(theme, cx))
            })
    }
}

/// Invisible edge & corner hitboxes enabling drag-resizing on Wayland, X11, and Windows.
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

fn cursor_element(show: bool, theme: ThemeColors) -> gpui::Div {
    div().w(px(1.5)).h(px(15.0)).flex_shrink_0().bg(if show {
        theme.accent
    } else {
        gpui::rgba(0x00000000)
    })
}

fn mono_font(weight: FontWeight) -> gpui::Font {
    let mut font = gpui::font("DejaVu Sans Mono");
    font.weight = weight;
    font
}

fn text_input_font() -> gpui::Font {
    let mut font = gpui::font(".SystemUIFont");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Noto Color Emoji".to_owned(),
        "Segoe UI Emoji".to_owned(),
    ]));
    font
}

/// Color-emoji font used as the *primary* family for emoji graphemes.
///
/// As a fallback this font loses shaping to monochrome symbol fonts that
/// also cover pictographs (DejaVu Sans covers U+1F600..U+1F623, for
/// example), which is what made emoji render whitewashed. Making it primary
/// for emoji graphemes guarantees the color glyphs are picked.
fn emoji_font() -> gpui::Font {
    let mut font = gpui::font("Noto Color Emoji");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec![
        "Segoe UI Emoji".to_owned(),
        "Noto Sans Symbols 2".to_owned(),
    ]));
    font
}
