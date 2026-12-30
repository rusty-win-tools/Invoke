use crate::{
    engine::{Catalog, Request},
    menu::{self, Status},
};
use pulse_ui::{self as p, Palette, egui::*};
use std::time::{Duration, Instant};

pub enum Intent {
    Clear,
    Request(Box<Request>),
}

pub struct Picker {
    catalog: Catalog,
    pub query: String,
    rows: Vec<usize>,
    selected: usize,
    focus: bool,
    scroll: bool,
    pub expires: Instant,
}

impl Picker {
    pub fn new(catalog: Catalog, query: String, ready_only: bool) -> Self {
        let rows = menu::filter(&catalog.commands, &query, ready_only);
        Self {
            catalog,
            query,
            rows,
            selected: 0,
            focus: true,
            scroll: true,
            expires: Instant::now() + Duration::from_secs(180),
        }
    }

    fn update_filter(&mut self, ready_only: bool) {
        self.rows = menu::filter(&self.catalog.commands, &self.query, ready_only);
        self.selected = 0;
        self.scroll = true;
    }

    fn move_focus(&mut self, offset: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(offset)
            .min(self.rows.len().saturating_sub(1));
        self.scroll = true;
    }

    fn bar(&mut self, ui: &mut Ui, t: Palette, ready_only: &mut bool) -> bool {
        let search = Id::new("command-search");
        let focused = ui.memory(|m| m.has_focus(search));
        let mut enter = false;
        if focused && !self.focus {
            ui.input_mut(|i| {
                for (key, offset) in [
                    (Key::ArrowUp, -1),
                    (Key::ArrowDown, 1),
                    (Key::PageUp, -6),
                    (Key::PageDown, 6),
                ] {
                    if i.consume_key(Modifiers::NONE, key) {
                        self.move_focus(offset);
                    }
                }
                let pressed = i.events.iter().any(|e| {
                    matches!(e, Event::Key {
                    key: Key::Enter, pressed: true, repeat: false, modifiers, ..
                } if modifiers.is_none())
                });
                enter = i.consume_key(Modifiers::NONE, Key::Enter) && pressed;
            });
        }
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 295.).max(100.);
            let text = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(search)
                    .desired_width(w)
                    .char_limit(180)
                    .hint_text("Search command, path or shortcut")
                    .margin(Margin::symmetric(10, 8))
                    .min_size(vec2(0., p::CONTROL)),
            );
            let clear = p::glyph_button(ui, "\u{e711}", "Clear search").clicked();
            if clear {
                self.query.clear();
            }
            if self.focus || clear || ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F)) {
                text.request_focus();
                self.focus = false;
            }
            let toggled = ui.checkbox(ready_only, "Ready only").changed();
            if text.changed() || toggled || clear {
                self.update_filter(*ready_only);
                enter = false;
            }
            p::badge(
                ui,
                t,
                &format!("{} / {}", self.rows.len(), self.catalog.commands.len()),
            );
        });
        enter
    }

    fn list(&mut self, ui: &mut Ui, t: Palette) {
        p::row(
            ui,
            t,
            &[
                ("Menu path", 0.57, Align::Min),
                ("Shortcut", 0.22, Align::Min),
                ("Availability", 0.21, Align::Min),
            ],
            true,
            false,
        );
        let height = (ui.available_height() - 120.).max(p::ROW * 2.);
        let mut area = ScrollArea::vertical()
            .id_salt("commands")
            .auto_shrink([false, false])
            .max_height(height);
        if std::mem::take(&mut self.scroll) {
            let row_y = self.selected as f32 * (p::ROW + ui.spacing().item_spacing.y);
            area = area.vertical_scroll_offset((row_y - (height - p::ROW) * 0.5).max(0.));
        }
        area.show_rows(ui, p::ROW, self.rows.len(), |ui, range| {
            for row in range {
                let c = &self.catalog.commands[self.rows[row]];
                let path = if c.checked {
                    format!("✓  {}", c.path)
                } else {
                    c.path.clone()
                };
                let response = p::row(
                    ui,
                    t,
                    &[
                        (&path, 0.57, Align::Min),
                        (&c.shortcut, 0.22, Align::Min),
                        (c.status.label(), 0.21, Align::Min),
                    ],
                    false,
                    row == self.selected,
                );
                if response
                    .on_hover_text(format!("{path}  {}\n{}", c.shortcut, c.status.detail()))
                    .clicked()
                {
                    self.selected = row;
                    self.focus = true;
                }
            }
        });
    }

    fn details(&self, ui: &mut Ui, t: Palette, enter: bool) -> Option<Intent> {
        let c = &self.catalog.commands[*self.rows.get(self.selected)?];
        let ready = c.status == Status::Ready;
        let clicked = p::panel(ui, t, |ui| {
            let clicked = ui
                .horizontal(|ui| {
                    let caption = if c.shortcut.is_empty() {
                        c.name.clone()
                    } else {
                        format!("{}  ·  {}", c.name, c.shortcut)
                    };
                    ui.allocate_ui_with_layout(
                        vec2((ui.available_width() - 188.).max(100.), p::CONTROL),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(Label::new(p::section(caption)).truncate())
                                .on_hover_text(&c.path);
                        },
                    );
                    ui.add_enabled_ui(ready, |ui| p::primary(ui, t, "Invoke  ·  Enter"))
                        .inner
                        .clicked()
                })
                .inner;
            ui.label(p::small(t, c.status.detail()));
            clicked
        });
        if ready && (clicked || enter) {
            return Some(Intent::Request(Box::new(Request::Invoke(
                self.catalog.target.clone(),
                c.clone(),
            ))));
        }
        None
    }

    pub fn show(&mut self, ui: &mut Ui, t: Palette, ready_only: &mut bool) -> Option<Intent> {
        let mut back = false;
        let mut clear = false;
        let mut refresh = false;
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.query.is_empty() {
                back = true;
            } else {
                self.query.clear();
                self.update_filter(*ready_only);
                self.focus = true;
            }
        }
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2((ui.available_width() - 400.).max(120.), p::CONTROL),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let app = &self.catalog.target.app;
                    ui.add(Label::new(p::section(app)).truncate())
                        .on_hover_text(app);
                },
            );
            refresh = ui.button("Refresh  ·  F5").clicked()
                || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5));
            clear = ui
                .button("Clear")
                .on_hover_text("Forget this app and its menu")
                .clicked();
            back |= ui.button("Return  ·  Esc").clicked();
        });
        if back {
            return Some(Intent::Request(Box::new(Request::Return(
                self.catalog.target.clone(),
            ))));
        }
        if clear {
            return Some(Intent::Clear);
        }
        if refresh {
            return Some(Intent::Request(Box::new(Request::Refresh(
                self.catalog.target.clone(),
            ))));
        }
        if self.catalog.commands.is_empty() {
            let message = if self.catalog.target.menu == 0 {
                "The window has no standard Win32 menu bar. Web interfaces, ribbons and custom controls often expose no such menu. Try a different app’s main window."
            } else {
                "No readable command labels are attached. Owner-drawn, private or dynamically created menus may not expose a usable list. Try refreshing after the app finishes loading."
            };
            p::empty(ui, t, "\u{e946}", "No accessible menu commands", message);
            return None;
        }
        let enter = self.bar(ui, t, ready_only);
        if self.rows.is_empty() {
            let hint = if *ready_only {
                "Disable Ready only to include commands that cannot be invoked, or clear the search."
            } else {
                "Try a shorter command name, menu path or keyboard shortcut."
            };
            p::empty(ui, t, "\u{e721}", "No matching commands", hint);
            return None;
        }
        self.list(ui, t);
        self.details(ui, t, enter)
    }
}
