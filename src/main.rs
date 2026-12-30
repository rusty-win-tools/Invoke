#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod menu;
mod picker;
mod settings;
mod win32;

use engine::{Reply, Request, Worker};
use picker::{Intent, Picker};
use pulse_ui::{self as p, Shell, eframe, egui::*, native};
use settings::{Chord, MODIFIERS, Settings};
use std::time::Instant;

fn main() {
    p::run("Invoke", Invoke::new);
}

struct Invoke {
    shell: Shell,
    own: isize,
    page: usize,
    prefs: Settings,
    draft: Chord,
    hotkey: Option<native::Hotkey>,
    registration_error: Option<String>,
    worker: Option<Worker>,
    busy: Option<&'static str>,
    query_on_refresh: String,
    picker: Option<Picker>,
    report: Option<String>,
}

impl Invoke {
    fn new(cc: &eframe::CreationContext<'_>, shell: Shell) -> Self {
        let (prefs, registration_error) = match Settings::load(&shell.dir) {
            Ok(prefs) => (prefs, None),
            Err(e) => (Settings::default(), Some(format!("Shortcut is off: {e}"))),
        };
        let mut app = Self {
            shell,
            own: native::window(cc),
            page: 0,
            draft: prefs.chord,
            prefs,
            hotkey: None,
            registration_error,
            worker: None,
            busy: None,
            query_on_refresh: String::new(),
            picker: None,
            report: None,
        };
        if app.prefs.enabled {
            app.register(&cc.egui_ctx, app.prefs.chord);
        }
        app
    }

    fn save(&mut self) {
        if let Err(e) = p::save(&self.shell.dir.join("shortcut"), self.prefs.encode()) {
            self.shell
                .notice(format!("Couldn’t save shortcut preferences: {e}"));
        }
    }

    fn register(&mut self, ctx: &Context, chord: Chord) -> bool {
        if self.own == 0 {
            self.registration_error =
                Some("Cannot identify the Invoke window. Restart the app.".into());
            return false;
        }
        // Register first so a conflicting replacement never loses the working shortcut.
        match native::Hotkey::register(ctx, self.own, chord.modifiers, chord.key.into()) {
            Ok(hotkey) => {
                self.hotkey = Some(hotkey);
                self.prefs.chord = chord;
                self.prefs.enabled = true;
                self.registration_error = None;
                true
            }
            Err(e) => {
                self.registration_error = Some(format!(
                    "{} unavailable. Try another combination. {e}",
                    chord.label()
                ));
                self.prefs.enabled = self.hotkey.is_some();
                false
            }
        }
    }

    fn disable(&mut self) {
        self.hotkey = None;
        self.prefs.enabled = false;
        self.registration_error = None;
        self.clear();
        self.save();
    }

    fn clear(&mut self) {
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
        self.busy = None;
        self.picker = None;
        self.report = None;
        self.query_on_refresh.clear();
    }

    fn begin(&mut self, ctx: &Context, request: Request) {
        self.page = 0;
        self.query_on_refresh = match request {
            Request::Refresh(_) => self
                .picker
                .as_ref()
                .map(|p| p.query.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.picker = None;
        self.report = None;
        self.busy = Some(match request {
            Request::Inspect(_) | Request::Refresh(_) => "Reading the app’s menu…",
            Request::Return(_) => "Returning to the app…",
            Request::Invoke(_, _) => "Rechecking the command…",
        });
        if self.worker.is_none() {
            match Worker::start(ctx, self.own) {
                Ok(worker) => self.worker = Some(worker),
                Err(e) => {
                    self.report = Some(format!("Could not start the menu reader: {e}"));
                    self.busy = None;
                    return;
                }
            }
        }
        if let Err(e) = self.worker.as_ref().unwrap().submit(request) {
            self.report = Some(e);
            self.worker = None;
            self.busy = None;
        }
    }

    fn update_requests(&mut self, ctx: &Context) {
        if let Some(hwnd) = self.hotkey.as_ref().and_then(native::Hotkey::take) {
            self.begin(ctx, Request::Inspect(hwnd));
        }
        if let Some(result) = self.worker.as_ref().and_then(Worker::take) {
            self.busy = None;
            let query = std::mem::take(&mut self.query_on_refresh);
            match result {
                Ok(Reply::Catalog(catalog)) => {
                    self.picker = Some(Picker::new(catalog, query, self.prefs.ready_only));
                }
                Ok(Reply::Returned) => (),
                Ok(Reply::Sent) => {
                    self.report = Some("Command requested. The app controls its result.".into())
                }
                Err(e) => self.report = Some(e),
            }
        }
        if let Some(picker) = &self.picker {
            let remaining = picker.expires.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.clear();
                self.report = Some("The three-minute menu snapshot expired. Press the shortcut in the target app again.".into());
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
    }

    fn heading(&mut self, ui: &mut Ui, title: &str) {
        let label = self.prefs.chord.label();
        let t = self.shell.t;
        p::header(ui, title, |ui| {
            if self.hotkey.is_some() {
                if ui.button("Turn off").clicked() {
                    self.disable();
                }
                p::badge(ui, t, &format!("On  ·  {label}"));
            } else {
                if p::primary(ui, t, &format!("Enable {label}")).clicked()
                    && self.register(ui.ctx(), self.prefs.chord)
                {
                    self.save();
                }
                p::badge(ui, t, "Off");
            }
        });
        if let Some(e) = &self.registration_error {
            ui.colored_label(t.warning, e);
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        if let Some(report) = &self.report {
            p::panel(ui, t, |ui| {
                ui.label(report);
            });
        }
        let chord = self.prefs.chord.label();
        let (title, message) = if self.hotkey.is_some() {
            (
                "Focus an app, then press the shortcut",
                format!(
                    "Press {chord} in a regular desktop window. Invoke will come forward with the app’s standard menu commands. Leave Invoke open or minimized."
                ),
            )
        } else {
            (
                "Search a Windows app’s menu",
                format!(
                    "Enable {chord} above, or pick a different shortcut. Then focus the app you want to search and use that shortcut. Nothing is read until you press it."
                ),
            )
        };
        p::empty(ui, t, "\u{e721}", title, &message);
        p::panel(ui, t, |ui| {
            ui.label(p::section("Browse before you act"));
            ui.label("Filter by title, path or shortcut. Use ↑ and ↓ to select a command. Only Ready items can run, and only on Enter or an explicit click on Invoke.");
            ui.label(p::small(t, "Classic Win32 menus only. Custom ribbons, web commands and protected windows may not be available. No typed shortcuts are replayed."));
            if ui.link("Set up the shortcut and review limits").clicked() {
                self.page = 1;
            }
        });
    }

    fn commands(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        self.heading(ui, "Commands");
        if let Some(message) = self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(message);
                if ui.button("Cancel").clicked()
                    || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                {
                    self.clear();
                }
            });
            return;
        }
        let Some(picker) = &mut self.picker else {
            ScrollArea::vertical().show(ui, |ui| self.welcome(ui));
            return;
        };
        let before = self.prefs.ready_only;
        let intent = picker.show(ui, t, &mut self.prefs.ready_only);
        if self.prefs.ready_only != before {
            self.save();
        }
        match intent {
            Some(Intent::Clear) => self.clear(),
            Some(Intent::Request(req)) => self.begin(ui.ctx(), *req),
            None => (),
        }
    }

    fn preferences(&mut self, ui: &mut Ui) {
        let t = self.shell.t;
        self.heading(ui, "Shortcut");
        ScrollArea::vertical().show(ui, |ui| {
            p::panel(ui, t, |ui| {
                ui.label(p::section("Search the foreground app"));
                ui.label("Choose a shortcut not used by your apps. Invoke remembers whether you enabled it. Closing the window releases it; minimizing keeps it available.");
                ui.horizontal_wrapped(|ui| {
                    for (value, text) in MODIFIERS {
                        ui.selectable_value(&mut self.draft.modifiers, value, text);
                    }
                    ComboBox::from_id_salt("key").width(76.).selected_text(char::from(self.draft.key).to_string()).show_ui(ui, |ui| {
                        for key in b'A'..=b'Z' {
                            ui.selectable_value(&mut self.draft.key, key, char::from(key).to_string());
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    let changed = self.draft != self.prefs.chord;
                    let button = if self.hotkey.is_some() { "Apply shortcut" } else { "Save shortcut" };
                    if ui.add_enabled(changed, Button::new(button)).clicked()
                        && (self.hotkey.is_none() || self.register(ui.ctx(), self.draft)) {
                        self.prefs.chord = self.draft;
                        self.registration_error = None;
                        self.save();
                    }
                    if ui.button("Default").clicked() { self.draft = Chord::default(); }
                    ui.label(p::small(t, format!("Selection: {}", self.draft.label())));
                });
            });
            p::panel(ui, t, |ui| {
                ui.label(p::section("What can run?"));
                ui.label("Only recognized English menu paths for Find, Go To, Select All, Zoom and a few view toggles can run. Other languages and unrecognized commands remain searchable. The app must expose a unique, enabled ID.");
                ui.label(p::small(t, "Invoke rechecks the target and command before asking the app to run it. It never guesses keyboard shortcuts or opens menus to reveal hidden items. Use it with apps you trust."));
                ui.label(p::small(t, "One menu snapshot stays in memory for up to three minutes. Clear it or turn off the shortcut to forget it immediately. Nothing from the selected app is saved."));
            });
            p::panel(ui, t, |ui| {
                ui.label(p::section("Inside Commands"));
                for (key, action) in [
                    ("Ctrl+F", "Focus search"), ("↑ / ↓   ·   PgUp / PgDn", "Move selection while searching"),
                    ("Enter", "Invoke the highlighted Ready command from search"),
                    ("Esc", "Clear the search, then return without invoking"),
                    ("F5", "Refresh this app’s menu"),
                ] {
                    p::property(ui, t, key, action);
                }
            });
        });
    }
}

impl eframe::App for Invoke {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.update_requests(ctx);
        self.shell.nav(
            ctx,
            &mut self.page,
            &[("\u{e721}", "Commands"), ("\u{e765}", "Shortcut")],
            "Ctrl+F   Search\n↑  ↓   Select\nEnter   Invoke\nEsc   Clear / return",
        );
        p::body(self.shell.t).show(ctx, |ui| match self.page {
            0 => self.commands(ui),
            _ => self.preferences(ui),
        });
        self.shell.finish(ctx);
    }
}
