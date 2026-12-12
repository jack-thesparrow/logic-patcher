//! GPUI window view for `logic-patcher-gui`, with fluid animations,
//! curved window frame, 8-edge drag-resizing, blinking cursor, and full CLI parity.
//!
//! Screen/panel rendering lives in submodules (`titlebar`, `identity`,
//! `tabs`, `log`, `footer`, `about`); this module holds the view struct,
//! event handling, text editing, and shared helpers.

pub(crate) use crate::state::{
    InputMode, LogEntry, LogKind, PatcherState, StatusKind, UpdateStatus,
};
pub(crate) use crate::theme::{AccentTheme, ThemeColors};
pub(crate) use crate::updater;
pub(crate) use crate::worker::{spawn_extract_job, spawn_patch_job};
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
pub(crate) use std::sync::mpsc::Receiver;
pub(crate) use std::time::Duration;
pub(crate) use unicode_segmentation::UnicodeSegmentation;

mod about;
mod extract_tab;
mod footer;
mod identity;
mod inspect_tab;
mod log;
mod tabs;
mod titlebar;

use about::{open_about_window_for, open_pirate_window_for};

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

/// Text-editing state for the two identity fields (name / roll):
/// focus, cursor and selection, plus the measured layout needed to map
/// pointer positions to grapheme indices. Kept together because every
/// identity-field interaction touches several of these at once.
struct TextEditState {
    active_field: Option<ActiveField>,
    cursor_visible: bool,
    cursor_pos: usize,
    selection_start: Option<usize>,
    input_bounds: [Option<Bounds<Pixels>>; 2],
    input_scroll: [Pixels; 2],
    grapheme_bounds: [Vec<Bounds<Pixels>>; 2],
    space_width: Pixels,
    space_measured: bool,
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
            text: TextEditState {
                active_field: Some(ActiveField::Name),
                cursor_visible: true,
                cursor_pos: 0,
                selection_start: None,
                input_bounds: [None, None],
                input_scroll: [px(0.0), px(0.0)],
                grapheme_bounds: std::array::from_fn(|_| Vec::new()),
                space_width: px(4.0),
                space_measured: false,
            },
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

        fn approach(current: f32, target: f32, rate: f32, snap: f32, dt: f32) -> (f32, bool) {
            let diff = target - current;
            if diff.abs() <= snap {
                (target, false)
            } else {
                let k = 1.0 - (-rate * dt).exp();
                (current + diff * k, true)
            }
        }

        let mut animating = false;

        let (v, a) = approach(
            self.display_progress,
            self.state.progress_fraction(),
            9.0,
            0.002,
            dt,
        );
        self.display_progress = v;
        animating |= a;

        let (v, a) = approach(
            self.options_anim,
            if self.options_open { 1.0 } else { 0.0 },
            13.0,
            0.004,
            dt,
        );
        self.options_anim = v;
        animating |= a;

        let (v, a) = approach(
            self.tab_anim,
            self.active_tab.index() as f32,
            13.0,
            0.002,
            dt,
        );
        self.tab_anim = v;
        animating |= a;

        let (v, a) = approach(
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

    fn text_mut(&mut self, field: ActiveField) -> &mut String {
        match field {
            ActiveField::Name => &mut self.state.name,
            ActiveField::Roll => &mut self.state.roll,
        }
    }

    fn field_index(field: ActiveField) -> usize {
        match field {
            ActiveField::Name => 0,
            ActiveField::Roll => 1,
        }
    }

    fn cursor_for_pointer(&self, field: ActiveField, pointer_x: Pixels) -> usize {
        let length = grapheme_count(self.text(field));
        let grapheme_bounds = &self.text.grapheme_bounds[Self::field_index(field)];
        if grapheme_bounds.len() == length {
            for (index, bounds) in grapheme_bounds.iter().enumerate() {
                let midpoint = bounds.origin.x + bounds.size.width / 2.0;
                if pointer_x <= midpoint {
                    return index;
                }
            }
            return length;
        }
        let Some(bounds) = self.text.input_bounds[Self::field_index(field)] else {
            return length;
        };
        let content_width = bounds.size.width - px(20.0);
        if content_width <= px(0.0) {
            return length;
        }
        let fraction = ((pointer_x - bounds.origin.x - px(10.0)
            + self.text.input_scroll[Self::field_index(field)])
            / content_width)
            .clamp(0.0, 1.0);
        (fraction * length as f32).round() as usize
    }

    fn selected_range(&self, field: ActiveField) -> Option<std::ops::Range<usize>> {
        let anchor = self.text.selection_start?;
        let end = self.text.cursor_pos.min(grapheme_count(self.text(field)));
        (anchor != end).then(|| anchor.min(end)..anchor.max(end))
    }

    fn clear_selection(&mut self) {
        self.text.selection_start = None;
    }

    fn move_cursor(&mut self, field: ActiveField, position: usize, extend: bool) {
        let position = position.min(grapheme_count(self.text(field)));
        if extend {
            self.text
                .selection_start
                .get_or_insert(self.text.cursor_pos);
        } else {
            self.clear_selection();
        }
        self.text.cursor_pos = position;
    }

    fn replace_selection(&mut self, field: ActiveField, replacement: &str) {
        let range = self
            .selected_range(field)
            .unwrap_or(self.text.cursor_pos..self.text.cursor_pos);
        let start = grapheme_byte_offset(self.text(field), range.start);
        let end = grapheme_byte_offset(self.text(field), range.end);
        self.text_mut(field).replace_range(start..end, replacement);
        self.text.cursor_pos = range.start + grapheme_count(replacement);
        self.clear_selection();
        match field {
            ActiveField::Name => self.state.name_invalid = false,
            ActiveField::Roll => self.state.roll_invalid = false,
        }
    }

    fn delete_range(&mut self, field: ActiveField, range: std::ops::Range<usize>) {
        let start = grapheme_byte_offset(self.text(field), range.start);
        let end = grapheme_byte_offset(self.text(field), range.end);
        self.text_mut(field).replace_range(start..end, "");
        self.text.cursor_pos = range.start;
        self.clear_selection();
    }

    fn backspace(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else if self.text.cursor_pos > 0 {
            self.delete_range(field, self.text.cursor_pos - 1..self.text.cursor_pos);
        }
    }

    fn delete_forward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let end = grapheme_count(self.text(field));
            if self.text.cursor_pos < end {
                self.delete_range(field, self.text.cursor_pos..self.text.cursor_pos + 1);
            }
        }
    }

    fn delete_word_backward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let start = word_backward(self.text(field), self.text.cursor_pos);
            self.delete_range(field, start..self.text.cursor_pos);
        }
    }

    fn delete_word_forward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let end = word_forward(self.text(field), self.text.cursor_pos);
            self.delete_range(field, self.text.cursor_pos..end);
        }
    }

    fn select_all(&mut self, field: ActiveField) {
        self.text.selection_start = Some(0);
        self.text.cursor_pos = grapheme_count(self.text(field));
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
            let sanitized: String = text
                .chars()
                .map(|c| {
                    if matches!(c, '\n' | '\r' | '\t') {
                        ' '
                    } else {
                        c
                    }
                })
                .collect();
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
        } else {
            cx.spawn(async move |this, cx| {
                if let Some(fh) = rfd::AsyncFileDialog::new().pick_folder().await {
                    let target_dir = fh.path().join("logic-patcher-assets");
                    let cancel = CancelToken::default();
                    let _ = this.update(cx, |view, cx| {
                        view.display_progress = 0.0;
                        view.state.begin_run(cancel.clone(), target_dir.clone());
                        view.state.logs.push(LogEntry {
                            kind: LogKind::Header,
                            text: format!(
                                "── Extracting & patching assets to {}",
                                target_dir.display()
                            ),
                        });
                        let rx = spawn_extract_job(
                            target_dir,
                            identity,
                            view.state.options.clone(),
                            cancel,
                        );
                        cx.notify();
                        view.poll_worker_events(rx, cx);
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

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

fn is_emoji_grapheme(grapheme: &str) -> bool {
    grapheme.chars().any(|character| {
        let cp = character as u32;
        matches!(
            cp,
            0x1F000..=0x1FAFF
                | 0x2600..=0x27BF
                | 0x2300..=0x23FF
                | 0x2B00..=0x2BFF
                | 0x203C
                | 0x2049
                | 0x2122
                | 0x2139
                | 0x2194..=0x2199
                | 0x21A9..=0x21AA
                | 0x24C2
                | 0x25AA..=0x25AB
                | 0x25B6
                | 0x25C0
                | 0x25FB..=0x25FE
                | 0x2934..=0x2935
                | 0x3030
                | 0x303D
                | 0x3297
                | 0x3299
                | 0xfe0f
        )
    })
}

/// Whether a variation selector is needed to request emoji presentation
/// (color glyphs) for this grapheme. Only applies to single-codepoint
/// graphemes whose base defaults to text presentation; ZWJ sequences, keycap
/// sequences and already-qualified graphemes are left alone.
fn needs_vs16(grapheme: &str) -> bool {
    if grapheme.contains('\u{fe0f}')
        || grapheme.contains('\u{200d}')
        || grapheme.contains('\u{20e3}')
    {
        return false;
    }
    let mut chars = grapheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }
    let cp = first as u32;
    matches!(
        cp,
        0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x2194..=0x2199
            | 0x21A9..=0x21AA
            | 0x231A..=0x231B
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x2600..=0x27BF
            | 0x2934..=0x2935
            | 0x2B00..=0x2BFF
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
    )
}

fn display_grapheme(grapheme: &str) -> String {
    if needs_vs16(grapheme) {
        format!("{grapheme}\u{fe0f}")
    } else {
        grapheme.to_owned()
    }
}

/// Split text into consecutive non-emoji / emoji runs for rich rendering.
/// ASCII text short-circuits to a single run (the overwhelmingly common
/// case for log lines, and keeps per-frame layout cheap during resizes).
fn emoji_runs(text: &str) -> Vec<(String, bool)> {
    if text.is_ascii() {
        return vec![(text.to_owned(), false)];
    }
    let mut runs: Vec<(String, bool)> = Vec::new();
    for grapheme in text.graphemes(true) {
        let emoji = is_emoji_grapheme(grapheme);
        let display = if emoji {
            display_grapheme(grapheme)
        } else {
            grapheme.to_owned()
        };
        match runs.last_mut() {
            Some((run, run_emoji)) if *run_emoji == emoji => run.push_str(&display),
            _ => runs.push((display, emoji)),
        }
    }
    runs
}

/// Like `emoji_runs`, but non-emoji runs are further split after each
/// space so a flex-wrap container can break lines at word boundaries
/// instead of clipping (used for log lines containing emoji).
fn wrap_tokens(text: &str) -> Vec<(String, bool)> {
    let mut tokens: Vec<(String, bool)> = Vec::new();
    for (run, emoji) in emoji_runs(text) {
        if emoji {
            tokens.push((run, true));
            continue;
        }
        let mut cur = String::new();
        for ch in run.chars() {
            cur.push(ch);
            if ch == ' ' && !cur.is_empty() {
                tokens.push((std::mem::take(&mut cur), false));
            }
        }
        if !cur.is_empty() {
            tokens.push((cur, false));
        }
    }
    tokens
}

fn contains_emoji(text: &str) -> bool {
    !text.is_ascii() && emoji_runs(text).iter().any(|(_, emoji)| *emoji)
}

/// Run divs with the color-emoji font applied to emoji runs (see
/// `emoji_font`). For single-line, no-wrap surfaces (path rows, status).
fn emoji_run_elements(text: &str) -> Vec<gpui::Div> {
    emoji_runs(text)
        .into_iter()
        .map(|(text, emoji)| {
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .font(if emoji {
                    emoji_font()
                } else {
                    text_input_font()
                })
                .child(text)
        })
        .collect()
}

fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

fn grapheme_byte_offset(text: &str, index: usize) -> usize {
    text.grapheme_indices(true)
        .nth(index)
        .map_or(text.len(), |(offset, _)| offset)
}

fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .any(|character| character.is_alphanumeric() || character == '_')
}

fn word_backward(text: &str, cursor: usize) -> usize {
    let graphemes: Vec<_> = text.graphemes(true).collect();
    let mut position = cursor.min(graphemes.len());
    while position > 0 && !is_word_grapheme(graphemes[position - 1]) {
        position -= 1;
    }
    while position > 0 && is_word_grapheme(graphemes[position - 1]) {
        position -= 1;
    }
    position
}

fn word_forward(text: &str, cursor: usize) -> usize {
    let graphemes: Vec<_> = text.graphemes(true).collect();
    let mut position = cursor.min(graphemes.len());
    while position < graphemes.len() && !is_word_grapheme(graphemes[position]) {
        position += 1;
    }
    while position < graphemes.len() && is_word_grapheme(graphemes[position]) {
        position += 1;
    }
    position
}

#[cfg(test)]
mod text_editing_tests {
    use super::{
        contains_emoji, display_grapheme, emoji_runs, grapheme_byte_offset, grapheme_count,
        is_emoji_grapheme, word_backward, word_forward, wrap_tokens,
    };

    #[test]
    fn grapheme_offsets_do_not_split_combining_or_emoji_sequences() {
        let text = "a🇮🇳e\u{301}";
        assert_eq!(grapheme_count(text), 3);
        assert_eq!(&text[..grapheme_byte_offset(text, 2)], "a🇮🇳");
    }

    #[test]
    fn word_navigation_skips_punctuation_and_whitespace() {
        let text = "one, two_three!";
        assert_eq!(word_forward(text, 0), 3);
        assert_eq!(word_forward(text, 3), 14);
        assert_eq!(word_backward(text, 14), 5);
    }

    #[test]
    fn emoji_graphemes_are_detected() {
        assert!(is_emoji_grapheme("😀"));
        assert!(is_emoji_grapheme("👩‍💻"));
        assert!(is_emoji_grapheme("❤️"));
        assert!(is_emoji_grapheme("🇮🇳"));
        assert!(!is_emoji_grapheme("a"));
        assert!(!is_emoji_grapheme(" "));
        assert!(!is_emoji_grapheme("é"));
    }

    #[test]
    fn text_presentation_emoji_get_vs16_color_request() {
        assert_eq!(display_grapheme("❤"), "❤️");
        assert_eq!(display_grapheme("☀"), "☀️");
        // Already-qualified, ZWJ sequences and default-emoji bases untouched.
        assert_eq!(display_grapheme("❤️"), "❤️");
        assert_eq!(display_grapheme("👩‍💻"), "👩‍💻");
        assert_eq!(display_grapheme("😀"), "😀");
        assert_eq!(display_grapheme("a"), "a");
    }

    #[test]
    fn emoji_runs_split_and_group() {
        assert_eq!(
            emoji_runs("plain ascii"),
            vec![("plain ascii".to_string(), false)]
        );
        assert_eq!(
            emoji_runs("patched 😀 file ❤.logic"),
            vec![
                ("patched ".to_string(), false),
                ("😀".to_string(), true),
                (" file ".to_string(), false),
                ("❤️".to_string(), true),
                (".logic".to_string(), false),
            ]
        );
        // Consecutive emoji stay in one run.
        assert_eq!(
            emoji_runs("a👩‍💻🇮🇳b"),
            vec![
                ("a".to_string(), false),
                ("👩‍💻🇮🇳".to_string(), true),
                ("b".to_string(), false),
            ]
        );
    }

    #[test]
    fn wrap_tokens_split_at_spaces() {
        assert_eq!(
            wrap_tokens("patched 😀 file one two"),
            vec![
                ("patched ".to_string(), false),
                ("😀".to_string(), true),
                (" ".to_string(), false),
                ("file ".to_string(), false),
                ("one ".to_string(), false),
                ("two".to_string(), false),
            ]
        );
        assert!(!contains_emoji("plain ascii log line"));
        assert!(contains_emoji("done 😀"));
    }
}
