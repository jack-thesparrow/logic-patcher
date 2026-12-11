use super::*;

impl PatcherView {
    pub(super) fn render_identity_box(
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
    pub(super) fn render_form_row(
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
                self.text.input_scroll[field_idx] = px(0.0);
            } else if self.text.active_field == Some(field)
                && let Some(bounds) = self.text.input_bounds[field_idx]
            {
                let visible = f32::from(bounds.size.width) - 20.0;
                let gb = &self.text.grapheme_bounds[field_idx];
                if visible > 40.0 && !gb.is_empty() {
                    let pos = self.text.cursor_pos.min(grapheme_count(value));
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
                    let off = f32::from(self.text.input_scroll[field_idx]);
                    let text_pos = painted_cursor + off;
                    let total = painted_end + off;
                    let mut new_off = off;
                    if painted_cursor < 0.0 {
                        new_off = text_pos;
                    } else if painted_cursor > visible - 24.0 {
                        new_off = text_pos - (visible - 24.0);
                    }
                    self.text.input_scroll[field_idx] =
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
        self.text.grapheme_bounds[Self::field_index(field)].clear();
        let is_active = self.text.active_field == Some(field);
        let show_cursor = is_active && self.text.cursor_visible && !self.state.running;
        let border_color = if invalid {
            theme.danger
        } else if is_active {
            theme.accent
        } else {
            theme.border
        };

        let cursor_pos = if is_active {
            self.text.cursor_pos.min(grapheme_count(value))
        } else {
            0
        };
        let selection = is_active.then(|| self.selected_range(field)).flatten();
        let input_font = text_input_font();
        let space_width = self.text.space_width;
        let mut text = div()
            .h_full()
            .flex()
            .flex_shrink_0()
            .ml(-self.text.input_scroll[Self::field_index(field)])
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
                        let bounds = &mut this.text.grapheme_bounds[Self::field_index(field)];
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
                            this.text.input_bounds[Self::field_index(field)] = Some(event.bounds);
                        },
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            this.text.active_field = Some(field);
                            this.text.cursor_pos = this.cursor_for_pointer(field, event.position.x);
                            this.text.selection_start = None;
                            this.text.cursor_visible = true;
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(
                        cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                            if event.dragging() && this.text.active_field == Some(field) {
                                this.text
                                    .selection_start
                                    .get_or_insert(this.text.cursor_pos);
                                this.text.cursor_pos =
                                    this.cursor_for_pointer(field, event.position.x);
                                this.text.cursor_visible = true;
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
}
