use super::*;

/// About window modes: the normal page, the brief unlock celebration, and
/// the hidden Pirate Mode (see crate::pirate). Undocumented on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AboutMode {
    Normal,
    Unlocking,
    Pirate,
}

pub(super) struct AboutView {
    accent_theme: AccentTheme,
    pub(super) focus_handle: FocusHandle,
    mode: AboutMode,
    /// True only for the standalone Pirate window opened by the hidden
    /// shortcut: it has no About page underneath, so EXIT closes it
    /// instead of reverting to Normal mode.
    standalone_pirate: bool,
    /// Whether this view engaged Pirate Mode (and so owes a matching
    /// `pirate::disengage()` — see pirate.rs engage/disengage).
    pirate_engaged: bool,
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
    pub(super) fn new(
        accent_theme: AccentTheme,
        pirate_initial: bool,
        standalone_pirate: bool,
        cx: &mut Context<Self>,
    ) -> Self {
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
            crate::pirate::engage();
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
            standalone_pirate,
            pirate_engaged: pirate_initial,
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
        if !self.pirate_engaged {
            self.pirate_engaged = true;
            crate::pirate::engage();
        }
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
        // Only a view that engaged Pirate Mode owes a disengage; the
        // last one out silences the chiptune and deactivates the hidden
        // mode for the main window's status line. A plain About window
        // closing must never stop a Pirate window still on screen.
        if self.pirate_engaged {
            crate::pirate::disengage();
        }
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
                                this.mode = AboutMode::Normal;
                                this.pirate_resized = false;
                                this.volume_dragging = false;
                                if this.pirate_engaged {
                                    this.pirate_engaged = false;
                                    crate::pirate::disengage();
                                }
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
                    // Shortcut: skip the About window entirely — open the
                    // standalone Pirate window and close this one. This
                    // About view never engaged Pirate Mode, so its Drop
                    // cannot stop the new window's chiptune.
                    let accent = this.accent_theme;
                    let bounds = about_bounds(window, true);
                    open_pirate_window_with_bounds(accent, bounds, cx);
                    window.remove_window();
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

pub(super) fn open_about_window_for(
    accent_theme: AccentTheme,
    pirate_initial: bool,
    window: &Window,
    cx: &mut App,
) {
    let bounds = about_bounds(window, pirate_initial);
    let _ = open_about_window(accent_theme, pirate_initial, false, bounds, cx);
}

/// The standalone Pirate window handle, so pressing the hidden shortcut
/// again raises the existing window instead of stacking duplicates.
static STANDALONE_PIRATE: std::sync::Mutex<Option<AnyWindowHandle>> = std::sync::Mutex::new(None);

/// Open the Pirate easter egg directly (hidden-shortcut entry point).
/// The About window is skipped entirely: no About page exists in this
/// window at any point, and EXIT closes it.
pub(super) fn open_pirate_window_for(accent_theme: AccentTheme, window: &Window, cx: &mut App) {
    let bounds = about_bounds(window, true);
    open_pirate_window_with_bounds(accent_theme, bounds, cx);
}

pub(super) fn open_pirate_window_with_bounds(
    accent_theme: AccentTheme,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) {
    {
        let mut slot = STANDALONE_PIRATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = *slot {
            if cx.windows().contains(&handle) {
                let _ = handle.update(cx, |_, window, _| window.activate());
                return;
            }
            *slot = None;
        }
    }
    let opened = open_about_window(accent_theme, true, true, bounds, cx);
    let mut slot = STANDALONE_PIRATE.lock().unwrap_or_else(|e| e.into_inner());
    *slot = opened;
}

fn open_about_window(
    accent_theme: AccentTheme,
    pirate_initial: bool,
    standalone_pirate: bool,
    bounds: Bounds<Pixels>,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let title = if standalone_pirate {
        "Captain's Patcher"
    } else {
        "About Logic Patcher"
    };
    let handle = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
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
            let view =
                cx.new(|cx| AboutView::new(accent_theme, pirate_initial, standalone_pirate, cx));
            let focus_handle = view.read(cx).focus_handle.clone();
            window.focus(&focus_handle, cx);
            // Raise above the main window instead of opening behind it.
            window.activate();
            view
        },
    );
    handle.ok().map(Into::into)
}
