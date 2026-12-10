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
    FontFallbacks, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Render, ResizeEdge, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, TextRun, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, px, relative, size,
};

use logic_patcher_core::{CancelToken, StudentIdentity};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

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
    cursor_pos: usize,
    selection_start: Option<usize>,
    input_bounds: [Option<Bounds<Pixels>>; 2],
    input_scroll: [Pixels; 2],
    grapheme_bounds: [Vec<Bounds<Pixels>>; 2],
    menu_open: bool,
    menu_anim: f32,
    theme_submenu_open: bool,
    options_open: bool,
    display_progress: f32,
    options_anim: f32,
    tab_anim: f32,
    prev_tab: Option<ActiveTab>,
    tab_trans_start: std::time::Instant,
    space_width: Pixels,
    space_measured: bool,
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
            cursor_pos: 0,
            selection_start: None,
            input_bounds: [None, None],
            input_scroll: [px(0.0), px(0.0)],
            grapheme_bounds: std::array::from_fn(|_| Vec::new()),
            menu_open: false,
            menu_anim: 0.0,
            theme_submenu_open: false,
            options_open: false,
            display_progress: 0.0,
            options_anim: 0.0,
            tab_anim: 0.0,
            prev_tab: None,
            tab_trans_start: std::time::Instant::now(),
            space_width: px(4.0),
            space_measured: false,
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
            // Hidden shortcut (no visible affordance anywhere): opens About
            // directly in its hidden mode for this window only.
            crate::pirate::set_active(true);
            open_about_window_for(self.accent_theme, true, window, cx);
            return;
        }

        if self.state.running {
            return;
        }
        let Some(field) = self.active_field else {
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
                    word_backward(self.text(field), self.cursor_pos),
                    false,
                ),
                "right" => self.move_cursor(
                    field,
                    word_forward(self.text(field), self.cursor_pos),
                    false,
                ),
                _ => return,
            }
            self.cursor_visible = true;
            cx.notify();
            return;
        }

        match key {
            "tab" => {
                self.active_field = Some(match field {
                    ActiveField::Name => ActiveField::Roll,
                    ActiveField::Roll => ActiveField::Name,
                });
                self.cursor_pos = 0;
                self.selection_start = None;
            }
            "backspace" => self.backspace(field),
            "delete" => self.delete_forward(field),
            "left" => self.move_cursor(field, self.cursor_pos.saturating_sub(1), shift),
            "right" => self.move_cursor(
                field,
                (self.cursor_pos + 1).min(grapheme_count(self.text(field))),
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
        self.cursor_visible = true;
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
        let grapheme_bounds = &self.grapheme_bounds[Self::field_index(field)];
        if grapheme_bounds.len() == length {
            for (index, bounds) in grapheme_bounds.iter().enumerate() {
                let midpoint = bounds.origin.x + bounds.size.width / 2.0;
                if pointer_x <= midpoint {
                    return index;
                }
            }
            return length;
        }
        let Some(bounds) = self.input_bounds[Self::field_index(field)] else {
            return length;
        };
        let content_width = bounds.size.width - px(20.0);
        if content_width <= px(0.0) {
            return length;
        }
        let fraction = ((pointer_x - bounds.origin.x - px(10.0)
            + self.input_scroll[Self::field_index(field)])
            / content_width)
            .clamp(0.0, 1.0);
        (fraction * length as f32).round() as usize
    }

    fn selected_range(&self, field: ActiveField) -> Option<std::ops::Range<usize>> {
        let anchor = self.selection_start?;
        let end = self.cursor_pos.min(grapheme_count(self.text(field)));
        (anchor != end).then(|| anchor.min(end)..anchor.max(end))
    }

    fn clear_selection(&mut self) {
        self.selection_start = None;
    }

    fn move_cursor(&mut self, field: ActiveField, position: usize, extend: bool) {
        let position = position.min(grapheme_count(self.text(field)));
        if extend {
            self.selection_start.get_or_insert(self.cursor_pos);
        } else {
            self.clear_selection();
        }
        self.cursor_pos = position;
    }

    fn replace_selection(&mut self, field: ActiveField, replacement: &str) {
        let range = self
            .selected_range(field)
            .unwrap_or(self.cursor_pos..self.cursor_pos);
        let start = grapheme_byte_offset(self.text(field), range.start);
        let end = grapheme_byte_offset(self.text(field), range.end);
        self.text_mut(field).replace_range(start..end, replacement);
        self.cursor_pos = range.start + grapheme_count(replacement);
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
        self.cursor_pos = range.start;
        self.clear_selection();
    }

    fn backspace(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else if self.cursor_pos > 0 {
            self.delete_range(field, self.cursor_pos - 1..self.cursor_pos);
        }
    }

    fn delete_forward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let end = grapheme_count(self.text(field));
            if self.cursor_pos < end {
                self.delete_range(field, self.cursor_pos..self.cursor_pos + 1);
            }
        }
    }

    fn delete_word_backward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let start = word_backward(self.text(field), self.cursor_pos);
            self.delete_range(field, start..self.cursor_pos);
        }
    }

    fn delete_word_forward(&mut self, field: ActiveField) {
        if let Some(range) = self.selected_range(field) {
            self.delete_range(field, range);
        } else {
            let end = word_forward(self.text(field), self.cursor_pos);
            self.delete_range(field, self.cursor_pos..end);
        }
    }

    fn select_all(&mut self, field: ActiveField) {
        self.selection_start = Some(0);
        self.cursor_pos = grapheme_count(self.text(field));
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
        let maximized = window.is_maximized();

        // Measure a real space advance once (the font never changes at
        // runtime). A whitespace-only text run collapses to zero width in
        // layout, so space graphemes are rendered as fixed-width blocks of
        // this width instead of glyphs. Measuring once keeps per-frame
        // render cost down, which matters during window drag-resize.
        if !self.space_measured {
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
            self.space_width = if measured_space > px(0.5) {
                measured_space
            } else {
                px(4.0)
            };
            self.space_measured = true;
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
    fn render_titlebar(
        &self,
        theme: ThemeColors,
        maximized: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
                            .w(px(32.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .bg(if self.menu_open {
                                theme.row_alt
                            } else {
                                gpui::rgba(0x00000000)
                            })
                            .hover(|s| s.bg(theme.row_alt))
                            .text_size(px(14.0))
                            .text_color(theme.text)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.theme_submenu_open = false;
                                this.menu_open = !this.menu_open;
                                cx.notify();
                            }))
                            // Drawn bars, not the U+2630 glyph: it is missing
                            // from the Windows font fallback chain and
                            // renders as a placeholder box there.
                            .child(if self.menu_open {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child("×")
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.5))
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .w(px(13.0))
                                            .h(px(1.8))
                                            .rounded(px(1.0))
                                            .bg(theme.text_muted),
                                    )
                                    .into_any_element()
                            }),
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
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("win-minimize")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.minimize_window();
                            })
                            .child(
                                div()
                                    .w(px(11.0))
                                    .h(px(1.5))
                                    .rounded(px(1.0))
                                    .bg(theme.text_muted),
                            ),
                    )
                    .child(
                        div()
                            .id("win-maximize")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.row_alt))
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.zoom_window();
                            })
                            .child(if maximized {
                                div()
                                    .relative()
                                    .w(px(12.0))
                                    .h(px(12.0))
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .right_0()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded(px(1.5))
                                            .border_1()
                                            .border_color(theme.text_muted),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded(px(1.5))
                                            .border_1()
                                            .border_color(theme.text_muted)
                                            .bg(theme.surface),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .w(px(11.0))
                                    .h(px(11.0))
                                    .rounded(px(2.0))
                                    .border_1()
                                    .border_color(theme.text_muted)
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .on_click(|_, window, _| {
                                window.remove_window();
                            })
                            .child("×"),
                    ),
            )
    }

    fn render_menu_dropdown(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.menu_anim.clamp(0.0, 1.0);
        // Closing is sequenced: the items fade out first (content_opacity
        // reaches 0 at p=0.25) and only then does the geometry collapse
        // (t stays 1 until p<0.65, then ease-in-out into the button). The
        // old single ease-out curve rushed at the end of closing and the
        // max-height clip visibly cut through half-faded menu text.
        // Opening keeps the previous single-curve morph untouched.
        let (t, content_opacity) = if self.menu_open {
            (ease_out_cubic(p), ease_out_cubic(p))
        } else {
            (
                ease_in_out_cubic((p / 0.65).clamp(0.0, 1.0)),
                smoothstep(((p - 0.25) / 0.5).clamp(0.0, 1.0)),
            )
        };
        // Morphs out of the hamburger button: grows from button width with a
        // pill-like radius that settles into a card, settling up into place.
        let width = 32.0 + (210.0 - 32.0) * t;
        div()
            .id("menu-backdrop")
            .absolute()
            // Starts below the titlebar so the hamburger button itself stays
            // clickable while the menu is open (click again to close).
            .top(px(36.0))
            .bottom_0()
            .left_0()
            .right_0()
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
                    // Backdrop starts at the titlebar's bottom edge (36px), so
                    // this offset is from there: starts 10px below the
                    // hamburger button, settles 2px below it.
                    .top(px(10.0 - 8.0 * t))
                    .left(px(10.0))
                    .w(px(width))
                    .max_h(px(260.0 * t))
                    .overflow_hidden()
                    .opacity(t)
                    .py(px(4.0 * t))
                    .rounded(px(16.0 - 10.0 * t))
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .opacity(content_opacity)
                            .child(
                                div()
                                    .id("menu-extract")
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .text_size(px(12.0))
                                    .hover(|s| s.bg(theme.row_alt))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_extract_and_patch(cx)
                                    }))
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspect_selected_or_pick(cx)
                                    }))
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.verify_selected_or_pick(cx)
                                    }))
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.menu_open = false;
                                        this.theme_submenu_open = false;
                                        // Reopening About always starts on the
                                        // normal page; the hidden mode only
                                        // appears in a window where it was
                                        // unlocked.
                                        open_about_window_for(this.accent_theme, false, window, cx);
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
                    ),
            )
            .when(self.theme_submenu_open, |el| {
                el.child(
                    div()
                        .id("theme-submenu")
                        .absolute()
                        .top(px(98.0))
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

    fn render_identity_box(
        &mut self,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Clone the field values so the rows can take &mut self (they reset
        // their grapheme hit-boxes) without overlapping borrows.
        let name = self.state.name.clone();
        let roll = self.state.roll.clone();
        let name_invalid = self.state.name_invalid;
        let roll_invalid = self.state.roll_invalid;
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
                &name,
                "e.g. Rahul Tudu",
                ActiveField::Name,
                name_invalid,
                theme,
                cx,
            ))
            .child(self.render_form_row(
                "Roll Number",
                &roll,
                "e.g. BT24CS001",
                ActiveField::Roll,
                roll_invalid,
                theme,
                cx,
            ))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_form_row(
        &mut self,
        label: &'static str,
        value: &str,
        placeholder: &'static str,
        field: ActiveField,
        invalid: bool,
        theme: ThemeColors,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Horizontal scroll follows the cursor: adjust this field's offset
        // (from last frame's painted bounds, before they are cleared below)
        // so the caret stays inside the visible portion of the field.
        {
            let field_idx = Self::field_index(field);
            if value.is_empty() {
                self.input_scroll[field_idx] = px(0.0);
            } else if self.active_field == Some(field)
                && let Some(bounds) = self.input_bounds[field_idx]
            {
                let visible = f32::from(bounds.size.width) - 20.0;
                let gb = &self.grapheme_bounds[field_idx];
                if visible > 40.0 && !gb.is_empty() {
                    let pos = self.cursor_pos.min(grapheme_count(value));
                    let rel_start = f32::from(bounds.origin.x) + 10.0;
                    let painted_end = {
                        let last = gb.last().unwrap();
                        f32::from(last.origin.x + last.size.width) - rel_start
                    };
                    let painted_cursor = if pos < gb.len() {
                        f32::from(gb[pos].origin.x) - rel_start
                    } else {
                        painted_end
                    };
                    let off = f32::from(self.input_scroll[field_idx]);
                    let text_pos = painted_cursor + off;
                    let total = painted_end + off;
                    let mut new_off = off;
                    if painted_cursor < 0.0 {
                        new_off = text_pos;
                    } else if painted_cursor > visible - 24.0 {
                        new_off = text_pos - (visible - 24.0);
                    }
                    self.input_scroll[field_idx] =
                        px(new_off.clamp(0.0, (total - visible).max(0.0)));
                }
            }
        }
        // Grapheme hit-boxes are rebuilt by prepaint later in this same frame.
        // Clearing here (render phase, before any prepaint runs) is what makes
        // the recorded bounds complete by the time mouse events are handled.
        // The previous code cleared them in the container's own prepaint,
        // which ran after the graphemes were recorded and wiped them, leaving
        // click-to-cursor mapping to fall back to a linear guess.
        self.grapheme_bounds[Self::field_index(field)].clear();
        let is_active = self.active_field == Some(field);
        let show_cursor = is_active && self.cursor_visible && !self.state.running;
        let border_color = if invalid {
            theme.danger
        } else if is_active {
            theme.accent
        } else {
            theme.border
        };

        let cursor_pos = if is_active {
            self.cursor_pos.min(grapheme_count(value))
        } else {
            0
        };
        let selection = is_active.then(|| self.selected_range(field)).flatten();
        let input_font = text_input_font();
        let space_width = self.space_width;
        let mut text = div()
            .h_full()
            .flex()
            .flex_shrink_0()
            .ml(-self.input_scroll[Self::field_index(field)])
            .items_center()
            .text_color(theme.text)
            .font(input_font.clone())
            .whitespace_nowrap();
        for (index, grapheme) in value.graphemes(true).enumerate() {
            if index == cursor_pos {
                text = text.child(cursor_element(show_cursor, theme));
            }
            let selected = selection
                .as_ref()
                .is_some_and(|range| range.contains(&index));
            let is_space = grapheme.chars().all(char::is_whitespace);
            // Emoji graphemes get the color-emoji font as their *primary*
            // family: as a mere fallback, monochrome symbol fonts that also
            // cover pictographs (e.g. DejaVu Sans) win shaping and the emoji
            // renders as a whitewashed outline.
            let font = if is_space || !is_emoji_grapheme(grapheme) {
                input_font.clone()
            } else {
                emoji_font()
            };
            let mut grapheme_div = div()
                .id((label, index))
                .flex_shrink_0()
                // Square corners + uniform height on every grapheme: the
                // old per-character 2px radius and content-sized heights
                // made the selection highlight a row of uneven pills with
                // scalloped gaps. Uniform 19px boxes abut into one block.
                .h(px(19.0))
                .flex()
                .items_center()
                .bg(if selected {
                    theme.accent
                } else {
                    gpui::rgba(0x00000000)
                })
                .text_color(if selected {
                    theme.window_bg
                } else {
                    theme.text
                })
                .font(font)
                .on_prepaint(cx.listener(
                    move |this, event: &gpui::InteractivityPrepaint, _, _| {
                        let bounds = &mut this.grapheme_bounds[Self::field_index(field)];
                        if bounds.len() <= index {
                            bounds.resize(index + 1, event.bounds);
                        } else {
                            bounds[index] = event.bounds;
                        }
                    },
                ));
            if is_space {
                // Whitespace-only text runs collapse to zero width in layout,
                // so render a fixed-width block of the measured space advance.
                grapheme_div = grapheme_div.w(space_width).h(px(19.0));
            } else {
                grapheme_div = grapheme_div.child(SharedString::from(display_grapheme(grapheme)));
            }
            text = text.child(grapheme_div);
        }
        if cursor_pos == grapheme_count(value) {
            text = text.child(cursor_element(show_cursor, theme));
        }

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
                    .min_h(px(30.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(theme.well)
                    .border_1()
                    .border_color(border_color)
                    .flex()
                    .items_center()
                    .text_size(px(13.0))
                    .font(input_font)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .cursor_text()
                    .on_prepaint(cx.listener(
                        move |this, event: &gpui::InteractivityPrepaint, _, _cx| {
                            this.input_bounds[Self::field_index(field)] = Some(event.bounds);
                        },
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            this.active_field = Some(field);
                            this.cursor_pos = this.cursor_for_pointer(field, event.position.x);
                            this.selection_start = None;
                            this.cursor_visible = true;
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(
                        cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                            if event.dragging() && this.active_field == Some(field) {
                                this.selection_start.get_or_insert(this.cursor_pos);
                                this.cursor_pos = this.cursor_for_pointer(field, event.position.x);
                                this.cursor_visible = true;
                                cx.notify();
                            }
                        }),
                    )
                    .when(value.is_empty(), |el| {
                        el.child(cursor_element(show_cursor, theme)).child(
                            div()
                                .h_full()
                                .flex()
                                .items_center()
                                .text_color(theme.text_muted)
                                .font(text_input_font())
                                .child(SharedString::from(placeholder)),
                        )
                    })
                    .when(!value.is_empty(), |el| {
                        el.child(text).child(div().w(px(0.0)))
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
    fn render_tab_content(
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

    /// Move the log scroll offset so the scrollbar thumb's top sits at
    /// `pointer_y - grab_dy` within the track.
    fn apply_scrollbar_drag(&mut self, pointer_y: Pixels) {
        let Some(track) = self.scrollbar_track else {
            return;
        };
        let view_h = f32::from(self.log_scroll_handle.bounds().size.height);
        let max_y = f32::from(self.log_scroll_handle.max_offset().y);
        if view_h <= 0.0 || max_y <= 0.0 || f32::from(track.size.height) <= 0.0 {
            return;
        }
        let thumb_h = (view_h / (view_h + max_y)).clamp(0.12, 1.0) * f32::from(track.size.height);
        let travel = (f32::from(track.size.height) - thumb_h).max(0.0);
        if travel <= 0.0 {
            return;
        }
        let top = f32::from(pointer_y - self.scrollbar_grab_dy - track.origin.y).clamp(0.0, travel);
        let frac = top / travel;
        let current = self.log_scroll_handle.offset();
        self.log_scroll_handle
            .set_offset(gpui::Point::new(current.x, px(-frac * max_y)));
    }

    fn render_inspect_tab(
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

    fn render_extract_tab(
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

    fn render_path_list(&mut self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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
        let cap = self.log_render_cap();
        let total = self.state.logs.len();
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.0)).child("Output Log"))
            .when(total > cap, |el| {
                el.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.text_muted)
                        .child(format!("showing last {cap} of {total} lines")),
                )
            })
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

    /// How many log lines to render: at least 500, and at least ~3 screens
    /// worth at the current log height so taller windows show more history.
    fn log_render_cap(&self) -> usize {
        let view_h = f32::from(self.log_scroll_handle.bounds().size.height);
        ((view_h / 17.0) as usize * 3).max(500)
    }

    fn render_log_view(&self, theme: ThemeColors, cx: &mut Context<Self>) -> impl IntoElement {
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
                    // Cap rendered lines (adaptively, see log_render_cap):
                    // building thousands of divs every frame is what made
                    // window drag-resize feel laggy. Copy/Clear still
                    // operate on the full log in state.
                    .children(
                        self.state.logs
                            [self.state.logs.len().saturating_sub(self.log_render_cap())..]
                            .iter()
                            .map(|entry| {
                                let color = theme.log_color(entry.kind);
                                if !contains_emoji(&entry.text) {
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.0))
                                        .text_color(color)
                                        .child(entry.text.clone())
                                } else {
                                    // Emoji tokens get the color-emoji font
                                    // as primary (same fix as the name/roll
                                    // inputs); as a fallback it loses to
                                    // monochrome symbol fonts and renders
                                    // whitewashed. Word-sized tokens in a
                                    // wrapping flex row let long lines wrap
                                    // at spaces instead of clipping.
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .text_size(px(12.0))
                                        .text_color(color)
                                        .children(wrap_tokens(&entry.text).into_iter().map(
                                            |(text, emoji)| {
                                                div()
                                                    .flex_shrink_1()
                                                    .min_w(px(0.0))
                                                    .font(if emoji {
                                                        emoji_font()
                                                    } else {
                                                        text_input_font()
                                                    })
                                                    .child(text)
                                            },
                                        ))
                                }
                            }),
                    ),
            )
            .when(show_scrollbar, |el| {
                el.child(
                    div()
                        .id("log-scrollbar")
                        .w(px(14.0))
                        .h_full()
                        .py(px(4.0))
                        .px(px(3.0))
                        .flex()
                        .flex_col()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                // Preserve the grab point within the thumb so
                                // it doesn't jump; clicks on the bare track
                                // center the thumb on the pointer instead.
                                if let Some(track) = this.scrollbar_track {
                                    let view_h =
                                        f32::from(this.log_scroll_handle.bounds().size.height);
                                    let max_y = f32::from(this.log_scroll_handle.max_offset().y);
                                    let track_h = f32::from(track.size.height);
                                    if view_h > 0.0 && max_y > 0.0 && track_h > 0.0 {
                                        let thumb_h =
                                            (view_h / (view_h + max_y)).clamp(0.12, 1.0) * track_h;
                                        let travel = (track_h - thumb_h).max(0.0);
                                        let cur = (-f32::from(this.log_scroll_handle.offset().y))
                                            .clamp(0.0, max_y);
                                        let thumb_top = track.origin.y + px(cur / max_y * travel);
                                        let dy = event.position.y - thumb_top;
                                        this.scrollbar_grab_dy =
                                            if dy >= px(0.0) && dy <= px(thumb_h) {
                                                dy
                                            } else {
                                                px(thumb_h / 2.0)
                                            };
                                    }
                                }
                                this.scrollbar_dragging = true;
                                this.apply_scrollbar_drag(event.position.y);
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .id("log-scrollbar-track")
                                .relative()
                                .w_full()
                                .h_full()
                                .rounded(px(4.0))
                                .bg(theme.surface)
                                .on_prepaint(cx.listener(
                                    |this, event: &gpui::InteractivityPrepaint, _, _| {
                                        this.scrollbar_track = Some(event.bounds);
                                    },
                                ))
                                .child(
                                    div()
                                        .id("log-scrollbar-thumb")
                                        .absolute()
                                        .top(relative(top_frac))
                                        .h(relative(thumb_frac))
                                        .w_full()
                                        .rounded(px(4.0))
                                        .bg(if self.scrollbar_dragging {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        })
                                        .hover(|s| s.bg(theme.accent)),
                                ),
                        ),
                )
            })
    }

    fn render_footer(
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
            crate::pirate::status_message(&self.state.status_text, running)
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
                                        ActiveTab::Extract => this.start_extract_and_patch(cx),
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

/// Minimal, draggable About window in classic patcher style.
/// About window modes: the normal page, the brief unlock celebration, and
/// the hidden Pirate Mode (see crate::pirate). Undocumented on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AboutMode {
    Normal,
    Unlocking,
    Pirate,
}

struct AboutView {
    accent_theme: AccentTheme,
    focus_handle: FocusHandle,
    mode: AboutMode,
    pirate_resized: bool,
    pirate_epoch: std::time::Instant,
    logo_clicks: u32,
    logo_last_click: std::time::Instant,
    unlock_start: std::time::Instant,
    volume: f32,
    muted: bool,
    volume_dragging: bool,
    vol_track: Option<Bounds<Pixels>>,
    chest_open_since: Option<std::time::Instant>,
    parrot_phrase: Option<String>,
    parrot_since: std::time::Instant,
    parrot_nonce: u64,
    log_idx: usize,
    log_nonce: u64,
    forbidden_stage: u8,
    version_clicks: u32,
    version_last_click: std::time::Instant,
    treasure_since: Option<std::time::Instant>,
}

impl AboutView {
    fn new(accent_theme: AccentTheme, pirate_initial: bool, cx: &mut Context<Self>) -> Self {
        // Gentle animation ticker for waves/parrot/unlock coins; only
        // repaints while not in Normal mode.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(110))
                    .await;
                let alive = this
                    .update(cx, |view, cx| {
                        if view.mode != AboutMode::Normal {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        if pirate_initial {
            crate::pirate::set_active(true);
            crate::pirate::play_theme(0.8);
        }
        let now = std::time::Instant::now();
        Self {
            accent_theme,
            focus_handle: cx.focus_handle(),
            mode: if pirate_initial {
                AboutMode::Pirate
            } else {
                AboutMode::Normal
            },
            pirate_resized: pirate_initial,
            pirate_epoch: now,
            logo_clicks: 0,
            logo_last_click: now,
            unlock_start: now,
            volume: 0.8,
            muted: false,
            volume_dragging: false,
            vol_track: None,
            chest_open_since: None,
            parrot_phrase: None,
            parrot_since: now,
            parrot_nonce: 0xB0B5,
            log_idx: 0,
            log_nonce: 0xA17,
            forbidden_stage: 0,
            version_clicks: 0,
            version_last_click: now,
            treasure_since: None,
        }
    }

    fn effective_volume(&self) -> f32 {
        if self.muted { 0.0 } else { self.volume }
    }

    fn begin_unlock(&mut self) {
        if self.mode != AboutMode::Normal {
            return;
        }
        crate::pirate::set_active(true);
        self.mode = AboutMode::Unlocking;
        self.unlock_start = std::time::Instant::now();
        self.pirate_epoch = self.unlock_start;
        crate::pirate::play_theme(self.effective_volume());
    }

    /// Five clicks on the logo within 2.5s unlocks Pirate Mode.
    fn on_logo_click(&mut self) {
        let now = std::time::Instant::now();
        if now.duration_since(self.logo_last_click) > Duration::from_millis(2500) {
            self.logo_clicks = 1;
        } else {
            self.logo_clicks += 1;
        }
        self.logo_last_click = now;
        if self.logo_clicks >= 5 {
            self.logo_clicks = 0;
            self.begin_unlock();
        }
    }

    /// Three quick clicks on the Pirate Mode version reveal the treasure.
    fn on_version_click(&mut self) {
        let now = std::time::Instant::now();
        if now.duration_since(self.version_last_click) > Duration::from_millis(2000) {
            self.version_clicks = 1;
        } else {
            self.version_clicks += 1;
        }
        self.version_last_click = now;
        if self.version_clicks >= 3 {
            self.version_clicks = 0;
            self.treasure_since = Some(now);
        }
    }

    fn set_volume_from_x(&mut self, x: Pixels) {
        let Some(track) = self.vol_track else {
            return;
        };
        if f32::from(track.size.width) <= 0.0 {
            return;
        }
        let frac = ((f32::from(x - track.origin.x)) / f32::from(track.size.width)).clamp(0.0, 1.0);
        self.volume = frac;
        if self.muted && frac > 0.0 {
            self.muted = false;
        }
        crate::pirate::set_volume(self.effective_volume());
    }
}

impl Drop for AboutView {
    fn drop(&mut self) {
        // Closing the About window always silences the chiptune and
        // deactivates the hidden mode for the main window's status line.
        crate::pirate::set_active(false);
        crate::pirate::stop_theme();
    }
}

impl AboutView {
    /// The 1.25s discovery celebration: skull emblem, gold coins bursting
    /// outward, and the announcement. Runs while the chiptune intro plays.
    fn render_unlocking(&self) -> gpui::Stateful<gpui::Div> {
        let elapsed = self.unlock_start.elapsed().as_secs_f32();
        let p = (elapsed / 1.25).clamp(0.0, 1.0);
        let e = ease_out_cubic(p);
        const COIN_OFFSETS: [(f32, f32); 10] = [
            (-120.0, -50.0),
            (-60.0, -95.0),
            (10.0, -115.0),
            (80.0, -80.0),
            (130.0, -35.0),
            (-150.0, 15.0),
            (145.0, 25.0),
            (-45.0, 65.0),
            (55.0, 85.0),
            (115.0, 55.0),
        ];
        let mut root = div()
            .id("pirate-unlock")
            .relative()
            .size_full()
            .rounded(px(12.0))
            .overflow_hidden()
            .bg(gpui::rgb(0x082636))
            .flex()
            .items_center()
            .justify_center();
        for (ox, oy) in COIN_OFFSETS {
            root = root.child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top(relative(0.5))
                    .ml(px(ox * e))
                    .mt(px(oy * e))
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded(px(4.0))
                    .bg(gpui::rgb(0xffd76a))
                    .opacity(1.0 - p),
            );
        }
        root.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(crate::pirate::pixel_art(crate::pirate::SKULL, 4.0).opacity(e))
                .child(
                    div()
                        .w(px(300.0))
                        .text_center()
                        .font(mono_font(FontWeight::BOLD))
                        .text_size(px(17.0))
                        .text_color(gpui::rgb(0xe3b341))
                        .opacity(e)
                        .child("ARRR! A SECRET HAS BEEN DISCOVERED!"),
                )
                .child(
                    div()
                        .font(mono_font(FontWeight::NORMAL))
                        .text_size(px(11.0))
                        .text_color(gpui::rgb(0x9fc3d4))
                        .opacity(e * 0.85)
                        .child("pirate mode engaged"),
                ),
        )
    }

    /// Pirate Mode: dark ocean, pixel art, interactive chest/parrot/log,
    /// forbidden button, version treasure, chiptune controls, and an exit.
    fn render_pirate(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let ocean = gpui::rgb(0x0a2a3f);
        let panel = gpui::rgb(0x0d344d);
        let sea_border = gpui::rgb(0x1f5b7a);
        let parchment = gpui::rgb(0xe8d5a8);
        let gold = gpui::rgb(0xe3b341);
        let sea_text = gpui::rgb(0x9fc3d4);
        let blood = gpui::rgb(0xb03a2e);

        let t = self.pirate_epoch.elapsed().as_secs_f32();
        let waves: Vec<gpui::Div> = (0..8)
            .map(|i| {
                let h = 3.0 + 2.5 * (0.5 + 0.5 * (t * 2.2 + i as f32 * 0.9).sin());
                div()
                    .w(px(13.0))
                    .h(px(h))
                    .rounded(px(2.0))
                    .bg(gpui::rgb(0x3e9bc4))
                    .opacity(0.85)
            })
            .collect();

        let squawk = self.parrot_since.elapsed();
        let parrot_frame =
            if squawk < Duration::from_millis(700) && (squawk.as_millis() / 110) % 2 == 1 {
                crate::pirate::PARROT_B
            } else {
                crate::pirate::PARROT_A
            };
        let parrot_bob = (t * 2.0).sin() * 1.5;

        let chest_e = self
            .chest_open_since
            .map(|s| ease_out_cubic((s.elapsed().as_secs_f32() / 0.35).clamp(0.0, 1.0)))
            .unwrap_or(0.0);

        let treasure_alpha = self
            .treasure_since
            .filter(|s| s.elapsed() < Duration::from_secs(4))
            .map(|s| 1.0 - s.elapsed().as_secs_f32() / 4.0)
            .unwrap_or(0.0);

        let vol_frac = if self.muted { 0.0 } else { self.volume };

        div()
            .id("pirate-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, window, _cx| {
                if event.keystroke.key.as_str() == "escape" {
                    window.remove_window();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if this.volume_dragging {
                    this.set_volume_from_x(event.position.x);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.volume_dragging {
                        this.volume_dragging = false;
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
            .bg(ocean)
            .text_color(parchment)
            .font(mono_font(FontWeight::NORMAL))
            // Header: skull over crossed swords, title, sound controls.
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_start()
                    .justify_between()
                    .px(px(12.0))
                    .pt(px(10.0))
                    .child(
                        div()
                            .w(px(64.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(crate::pirate::pixel_art(crate::pirate::SKULL, 2.5))
                            .child(
                                crate::pirate::pixel_art(crate::pirate::SWORDS, 2.0).mt(px(-4.0)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .pt(px(6.0))
                            .child(
                                div()
                                    .font(mono_font(FontWeight::BOLD))
                                    .text_size(px(17.0))
                                    .text_color(gold)
                                    .child("CAPTAIN'S PATCHER"),
                            )
                            .child(
                                div()
                                    .font(mono_font(FontWeight::BOLD))
                                    .text_size(px(11.0))
                                    .text_color(gpui::rgb(0xe07a5f))
                                    .child("ARRR, MATEY!"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(150.0))
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .id("pirate-mute")
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(sea_border)
                                    .bg(panel)
                                    .font(mono_font(FontWeight::BOLD))
                                    .text_size(px(10.0))
                                    .text_color(parchment)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.muted = !this.muted;
                                        crate::pirate::set_volume(this.effective_volume());
                                        cx.notify();
                                    }))
                                    .child(format!(
                                        "SOUND {}",
                                        if self.muted { "OFF" } else { "ON" }
                                    )),
                            )
                            .child(
                                div()
                                    .id("pirate-vol")
                                    .relative()
                                    .w(px(120.0))
                                    .h(px(10.0))
                                    .rounded(px(5.0))
                                    .bg(panel)
                                    .border_1()
                                    .border_color(sea_border)
                                    .cursor_pointer()
                                    .on_prepaint(cx.listener(
                                        |this, event: &gpui::InteractivityPrepaint, _, _| {
                                            this.vol_track = Some(event.bounds);
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.volume_dragging = true;
                                            this.set_volume_from_x(event.position.x);
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .top_0()
                                            .bottom_0()
                                            .w(relative(vol_frac))
                                            .rounded(px(5.0))
                                            .bg(gold),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(16.0))
                    .pb(px(4.0))
                    .text_center()
                    .text_size(px(11.0))
                    .text_color(sea_text)
                    .child("The seas be rough, the files be cursed, but the patches must sail!"),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .gap(px(10.0))
                    .px(px(12.0))
                    // Left column: ship, animated waves, clickable parrot.
                    .child(
                        div()
                            .w(px(150.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(crate::pirate::pixel_art(crate::pirate::SHIP, 3.0))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(3.0))
                                    .items_end()
                                    .h(px(8.0))
                                    .children(waves),
                            )
                            .child(
                                div()
                                    .id("pirate-parrot")
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.parrot_since = std::time::Instant::now();
                                        let idx = crate::pirate::pick_index(
                                            crate::pirate::PARROT_PHRASES.len(),
                                            &mut this.parrot_nonce,
                                        );
                                        this.parrot_phrase =
                                            Some(crate::pirate::PARROT_PHRASES[idx].to_string());
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .h(px(34.0))
                                            .flex()
                                            .items_end()
                                            .justify_center()
                                            .pb(px(4.0))
                                            .when(self.parrot_phrase.is_some(), |el| {
                                                el.child(
                                                    div()
                                                        .max_w(px(148.0))
                                                        .px(px(8.0))
                                                        .py(px(3.0))
                                                        .rounded(px(8.0))
                                                        .bg(parchment)
                                                        .text_color(gpui::rgb(0x2a1c12))
                                                        .text_size(px(11.0))
                                                        .text_center()
                                                        .child(self.parrot_phrase.clone().unwrap()),
                                                )
                                            }),
                                    )
                                    .child(
                                        crate::pirate::pixel_art(parrot_frame, 3.0)
                                            .mt(px(parrot_bob)),
                                    ),
                            ),
                    )
                    // Center column: treasure chest + Captain's Log.
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("pirate-chest")
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.chest_open_since = if this.chest_open_since.is_some() {
                                            None
                                        } else {
                                            Some(std::time::Instant::now())
                                        };
                                        cx.notify();
                                    }))
                                    .child(
                                        crate::pirate::pixel_art(crate::pirate::CHEST_LID, 3.5)
                                            .mt(px(-5.0 * chest_e)),
                                    )
                                    .child(
                                        div()
                                            .h(px(14.0 * chest_e))
                                            .overflow_hidden()
                                            .opacity(chest_e)
                                            .child(crate::pirate::pixel_art(
                                                crate::pirate::CHEST_COINS,
                                                3.5,
                                            )),
                                    )
                                    .child(crate::pirate::pixel_art(
                                        crate::pirate::CHEST_BASE,
                                        3.5,
                                    )),
                            )
                            .child(
                                div()
                                    .h(px(30.0))
                                    .flex()
                                    .items_start()
                                    .justify_center()
                                    .when(self.chest_open_since.is_some(), |el| {
                                        el.child(
                                            div()
                                                .max_w(px(280.0))
                                                .text_center()
                                                .text_size(px(11.0))
                                                .text_color(gold)
                                                .opacity(chest_e)
                                                .child(crate::pirate::CHEST_MESSAGE),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("pirate-log")
                                    .flex_1()
                                    .min_h(px(56.0))
                                    .w_full()
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(panel)
                                    .border_1()
                                    .border_color(sea_border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let mut idx = crate::pirate::pick_index(
                                            crate::pirate::CAPTAIN_LOGS.len(),
                                            &mut this.log_nonce,
                                        );
                                        if idx == this.log_idx {
                                            idx = (idx + 1) % crate::pirate::CAPTAIN_LOGS.len();
                                        }
                                        this.log_idx = idx;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .font(mono_font(FontWeight::BOLD))
                                            .text_size(px(11.0))
                                            .text_color(gold)
                                            .pb(px(4.0))
                                            .child("CAPTAIN'S LOG — CLICK FOR MORE"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(parchment)
                                            .child(crate::pirate::CAPTAIN_LOGS[self.log_idx]),
                                    ),
                            ),
                    )
                    // Right column: forbidden patch, version treasure.
                    .child(
                        div()
                            .w(px(140.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .when(self.forbidden_stage == 0, |el| {
                                el.child(
                                    div()
                                        .id("pirate-forbidden")
                                        .w_full()
                                        .py(px(9.0))
                                        .rounded(px(8.0))
                                        .bg(gpui::rgb(0x6e1f16))
                                        .border_1()
                                        .border_color(blood)
                                        .font(mono_font(FontWeight::BOLD))
                                        .text_size(px(11.0))
                                        .text_color(parchment)
                                        .text_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.forbidden_stage = 1;
                                            cx.notify();
                                        }))
                                        .child("FORBIDDEN PATCH"),
                                )
                            })
                            .when(self.forbidden_stage == 1, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .font(mono_font(FontWeight::BOLD))
                                                .text_size(px(10.0))
                                                .text_color(gpui::rgb(0xe07a5f))
                                                .text_center()
                                                .child(crate::pirate::FORBIDDEN_WARNING),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("pirate-proceed")
                                                        .flex_1()
                                                        .py(px(6.0))
                                                        .rounded(px(6.0))
                                                        .bg(blood)
                                                        .font(mono_font(FontWeight::BOLD))
                                                        .text_size(px(10.0))
                                                        .text_color(parchment)
                                                        .text_center()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.forbidden_stage = 2;
                                                            cx.notify();
                                                        }))
                                                        .child("PROCEED"),
                                                )
                                                .child(
                                                    div()
                                                        .id("pirate-nevermind")
                                                        .flex_1()
                                                        .py(px(6.0))
                                                        .rounded(px(6.0))
                                                        .border_1()
                                                        .border_color(sea_border)
                                                        .font(mono_font(FontWeight::BOLD))
                                                        .text_size(px(10.0))
                                                        .text_color(sea_text)
                                                        .text_center()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.forbidden_stage = 0;
                                                            cx.notify();
                                                        }))
                                                        .child("NEVER MIND"),
                                                ),
                                        ),
                                )
                            })
                            .when(self.forbidden_stage == 2, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .font(mono_font(FontWeight::BOLD))
                                                .text_size(px(11.0))
                                                .text_color(gold)
                                                .text_center()
                                                .child(crate::pirate::FORBIDDEN_OUTCOME),
                                        )
                                        .child(
                                            div()
                                                .id("pirate-forbidden-back")
                                                .px(px(10.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .border_1()
                                                .border_color(sea_border)
                                                .font(mono_font(FontWeight::BOLD))
                                                .text_size(px(10.0))
                                                .text_color(sea_text)
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.forbidden_stage = 0;
                                                    cx.notify();
                                                }))
                                                .child("BACK"),
                                        ),
                                )
                            })
                            .child(div().flex_1().min_h(px(0.0)))
                            .when(treasure_alpha > 0.0, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(4.0))
                                        .opacity(treasure_alpha)
                                        .child(div().flex().gap(px(4.0)).children((0..5).map(
                                            |_| {
                                                div()
                                                    .w(px(8.0))
                                                    .h(px(8.0))
                                                    .rounded(px(4.0))
                                                    .bg(gold)
                                            },
                                        )))
                                        .child(
                                            div()
                                                .font(mono_font(FontWeight::BOLD))
                                                .text_size(px(10.0))
                                                .text_color(gold)
                                                .text_center()
                                                .child(crate::pirate::VERSION_TREASURE),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .id("pirate-version")
                                    .self_end()
                                    .font(mono_font(FontWeight::NORMAL))
                                    .text_size(px(11.0))
                                    .text_color(sea_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.on_version_click();
                                        cx.notify();
                                    }))
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_t_1()
                    .border_color(sea_border)
                    .child(
                        div()
                            .font(mono_font(FontWeight::NORMAL))
                            .text_size(px(9.0))
                            .text_color(sea_text)
                            .child("BUILT WITH RUST. POWERED BY RUM. (NOT REALLY.)"),
                    )
                    .child(
                        div()
                            .font(mono_font(FontWeight::NORMAL))
                            .text_size(px(9.0))
                            .text_color(sea_text)
                            .opacity(0.7)
                            .child("psst… everything be clickable"),
                    )
                    .child(
                        div()
                            .id("pirate-exit")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(gold)
                            .font(mono_font(FontWeight::BOLD))
                            .text_size(px(10.0))
                            .text_color(gpui::rgb(0x2a1c12))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.mode = AboutMode::Normal;
                                this.pirate_resized = false;
                                this.volume_dragging = false;
                                crate::pirate::set_active(false);
                                crate::pirate::stop_theme();
                                window.resize(size(px(400.0), px(225.0)));
                                cx.notify();
                            }))
                            .child("EXIT PIRATE MODE"),
                    ),
            )
    }
}

impl Focusable for AboutView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ThemeColors::from_appearance(window.appearance(), self.accent_theme);

        // Unlocking -> Pirate transition after the celebration, growing the
        // window (anchored top-left; About was centered on the main window
        // with room to spare at 560x420).
        if self.mode == AboutMode::Unlocking
            && self.unlock_start.elapsed() > Duration::from_millis(1250)
        {
            self.mode = AboutMode::Pirate;
            if !self.pirate_resized {
                self.pirate_resized = true;
                window.resize(size(px(560.0), px(420.0)));
            }
        }
        match self.mode {
            AboutMode::Unlocking => return self.render_unlocking().into_any_element(),
            AboutMode::Pirate => return self.render_pirate(cx).into_any_element(),
            AboutMode::Normal => {}
        }

        div()
            .id("about-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let mods = &event.keystroke.modifiers;
                if key == "escape" {
                    window.remove_window();
                } else if (mods.control || mods.platform) && mods.shift && key == "p" {
                    this.begin_unlock();
                    cx.notify();
                }
            }))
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
                            .w(px(40.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .hover(|s| s.bg(theme.danger).text_color(theme.accent_text))
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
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
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("about-logo")
                                    .w(px(44.0))
                                    .h(px(44.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(8.0))
                                    .bg(theme.surface)
                                    .border_1()
                                    .border_color(theme.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.on_logo_click();
                                        cx.notify();
                                    }))
                                    .child(div().text_size(px(24.0)).child("⚓")),
                            )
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
            .into_any_element()
    }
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
        "Apple Color Emoji".to_owned(),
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
        "Apple Color Emoji".to_owned(),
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

/// Centered About bounds over the given (main) window; Pirate Mode opens
/// larger so the pixel art has room to breathe.
fn about_bounds(window: &Window, pirate: bool) -> Bounds<Pixels> {
    let wb = window.bounds();
    let size = if pirate {
        size(px(560.0), px(420.0))
    } else {
        size(px(400.0), px(225.0))
    };
    Bounds {
        origin: gpui::Point::new(
            wb.origin.x + (wb.size.width - size.width) / 2.0,
            wb.origin.y + (wb.size.height - size.height) / 2.0,
        ),
        size,
    }
}

fn open_about_window_for(
    accent_theme: AccentTheme,
    pirate_initial: bool,
    window: &Window,
    cx: &mut App,
) {
    let bounds = about_bounds(window, pirate_initial);
    open_about_window(accent_theme, pirate_initial, bounds, cx);
}

fn open_about_window(
    accent_theme: AccentTheme,
    pirate_initial: bool,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) {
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
            let view = cx.new(|cx| AboutView::new(accent_theme, pirate_initial, cx));
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            // Raise above the main window instead of opening behind it.
            window.activate();
            view
        },
    );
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
