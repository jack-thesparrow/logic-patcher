//! Pirate Mode view: the unlock celebration and the pirate page.
//!
//! Own GPUI root view since the Phase-4 split: it enters either by
//! replacing the About root after the 5-click logo unlock (same
//! window morphs About -> Unlocking -> Pirate, EXIT returns to a
//! fresh About root), or as the standalone shortcut window (EXIT
//! closes it). Engagement ownership transfers with the root swap:
//! the replaced view is dropped only after the callback returns
//! (`Window::defer`), and `Drop` disengages exactly once.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PirateMode {
    Unlocking,
    Pirate,
}

pub(super) struct PirateView {
    accent_theme: AccentTheme,
    pub(super) focus_handle: FocusHandle,
    mode: PirateMode,
    /// True only for the standalone Pirate window opened by the hidden
    /// shortcut: it has no About page underneath, so EXIT closes it
    /// instead of returning to About.
    standalone_pirate: bool,
    /// Whether this view engaged Pirate Mode (and so owes a matching
    /// `pirate::disengage()` — see pirate engage/disengage).
    pirate_engaged: bool,
    pirate_resized: bool,
    pirate_epoch: std::time::Instant,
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

fn spawn_ticker(cx: &mut Context<PirateView>) {
    // Gentle animation ticker for waves/parrot/unlock coins. This view
    // only exists in Unlocking/Pirate modes, so repaint every tick
    // (the pre-split AboutView ticked only while mode != Normal).
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            let alive = this
                .update(cx, |_view, cx| {
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
        }
    })
    .detach();
}

impl PirateView {
    /// Enter Pirate Mode from the About page's logo unlock. The caller
    /// (AboutView) has already engaged pirate mode and started the
    /// theme; ownership transfers to this view.
    pub(super) fn new_unlocking(accent_theme: AccentTheme, cx: &mut Context<Self>) -> Self {
        spawn_ticker(cx);
        let now = std::time::Instant::now();
        Self {
            accent_theme,
            focus_handle: cx.focus_handle(),
            mode: PirateMode::Unlocking,
            standalone_pirate: false,
            pirate_engaged: true,
            pirate_resized: false,
            pirate_epoch: now,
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

    /// Standalone Pirate window (hidden shortcut): engages pirate mode
    /// and starts the theme immediately, no unlock celebration.
    pub(super) fn new_standalone(accent_theme: AccentTheme, cx: &mut Context<Self>) -> Self {
        spawn_ticker(cx);
        crate::pirate::engage();
        crate::pirate::play_theme(0.8);
        let now = std::time::Instant::now();
        Self {
            accent_theme,
            focus_handle: cx.focus_handle(),
            mode: PirateMode::Pirate,
            standalone_pirate: true,
            pirate_engaged: true,
            pirate_resized: true,
            pirate_epoch: now,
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

impl Drop for PirateView {
    fn drop(&mut self) {
        // Only a view that engaged Pirate Mode owes a disengage; the
        // last one out silences the chiptune and deactivates the hidden
        // mode for the main window's status line. A plain About window
        // closing must never stop a Pirate window still on screen.
        if self.pirate_engaged {
            crate::pirate::disengage();
        }
    }
}

impl PirateView {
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
                                                .child(crate::pirate::version_treasure()),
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
                                if this.standalone_pirate {
                                    // Shortcut-opened window: there is no
                                    // About page underneath, so EXIT closes
                                    // the window (Drop disengages/stops).
                                    window.remove_window();
                                    return;
                                }
                                this.volume_dragging = false;
                                if this.pirate_engaged {
                                    this.pirate_engaged = false;
                                    crate::pirate::disengage();
                                }
                                window.resize(size(px(400.0), px(225.0)));
                                let accent = this.accent_theme;
                                // Swap this Pirate root for a fresh About
                                // root (deferred until this callback's
                                // borrow of the view is released).
                                window.defer(cx, move |window, cx| {
                                    window.replace_root(cx, |window, cx| {
                                        let view = super::about::AboutView::new(accent, cx);
                                        let focus_handle = view.focus_handle.clone();
                                        window.focus(&focus_handle, cx);
                                        view
                                    });
                                });
                                cx.notify();
                            }))
                            .child("EXIT PIRATE MODE"),
                    ),
            )
    }
}

impl Focusable for PirateView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PirateView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Unlocking -> Pirate transition after the celebration, growing the
        // window (anchored top-left; About was centered on the main window
        // with room to spare at 560x420).
        if self.mode == PirateMode::Unlocking
            && self.unlock_start.elapsed() > Duration::from_millis(1250)
        {
            self.mode = PirateMode::Pirate;
            if !self.pirate_resized {
                self.pirate_resized = true;
                window.resize(size(px(560.0), px(420.0)));
            }
        }
        match self.mode {
            PirateMode::Unlocking => self.render_unlocking().into_any_element(),
            PirateMode::Pirate => self.render_pirate(cx).into_any_element(),
        }
    }
}
