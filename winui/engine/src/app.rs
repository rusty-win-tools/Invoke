use anyhow::{Context, Result, bail, ensure};
use rusty_invoke_engine::{
    engine::Snapshot,
    hotkey::Hotkey,
    menu::{self, Status},
    settings::{Chord, MODIFIERS, Settings},
    win32::Windows,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Engine {
    prefs: Option<Settings>,
    hotkey: Option<Hotkey>,
    snapshot: Option<Snapshot>,
    generation: u64,
}

#[derive(Deserialize)]
struct Shortcut {
    modifiers: u32,
    letter: String,
}

fn chord(request: &Value) -> Result<Chord> {
    let Shortcut { modifiers, letter } =
        serde_json::from_value(request.clone()).context("Choose a modifier pair and a letter.")?;
    let key = letter.as_bytes();
    ensure!(
        MODIFIERS.iter().any(|pair| pair.0 == modifiers)
            && key.len() == 1
            && key[0].is_ascii_uppercase(),
        "Choose supported modifiers and one letter A–Z."
    );
    Ok(Chord {
        modifiers,
        key: key[0],
    })
}

fn results(snapshot: &Snapshot, generation: u64, request: &Value, ready_only: bool) -> Value {
    let query = request["query"].as_str().unwrap_or_default();
    let rows = menu::filter(&snapshot.commands, query, ready_only);
    let last_page = rows.len().saturating_sub(1) / 100;
    let page = (request["page"].as_u64().unwrap_or(0) as usize).min(last_page);
    let items = rows.iter().skip(page * 100).take(100).map(|&index| {
        let command = &snapshot.commands[index];
        json!({"index":index,"path":command.path,"name":command.name,"shortcut":command.shortcut,
            "checked":command.checked,"status":command.status.label(),"detail":command.status.detail(),
            "ready":command.status == Status::Ready})
    }).collect::<Vec<_>>();
    json!({"generation":generation,"app":snapshot.target.app,"total":snapshot.commands.len(),"matches":rows.len(),
        "page":page,"items":items,"pid":std::process::id()})
}

impl Engine {
    fn settings(&mut self) -> Result<Settings> {
        if let Some(prefs) = &self.prefs {
            return Ok(prefs.clone());
        }
        let mut prefs = Settings::load(&crate::data_dir()?)?;
        // Only a deliberate click may register a system-wide shortcut for this session.
        prefs.enabled = false;
        self.prefs = Some(prefs.clone());
        Ok(prefs)
    }

    fn save(&mut self, settings: Settings) -> Result<()> {
        crate::store::save(&crate::data_dir()?.join("shortcut"), settings.encode())?;
        self.prefs = Some(settings);
        Ok(())
    }

    fn status(&mut self) -> Result<Value> {
        let settings = self.settings()?;
        Ok(
            json!({"enabled":self.hotkey.is_some(),"label":settings.chord.label(),
            "modifiers":settings.chord.modifiers,"letter":char::from(settings.chord.key),"ready":settings.ready_only,
            "choices":MODIFIERS.map(|(mask,label)| json!({"mask":mask,"label":label}))}),
        )
    }

    fn clear(&mut self) {
        self.snapshot = None;
        self.generation += 1;
    }

    fn register(&mut self, request: &Value) -> Result<Value> {
        ensure!(
            request["requested"] == true && request["confirmed"] == true,
            "Enable the shortcut manually."
        );
        let owner: isize = request["owner"]
            .as_i64()
            .context("No Invoke window.")?
            .try_into()?;
        let mut settings = self.settings()?;
        settings.chord = chord(request)?;
        if self
            .hotkey
            .as_ref()
            .is_some_and(|h| h.chord == settings.chord && h.owner == owner && h.running())
        {
            return self.status();
        }
        // Keep the existing registration until both its replacement and the preference save succeed.
        let replacement = Hotkey::register(settings.chord, owner)?;
        self.save(settings)?;
        self.hotkey = Some(replacement);
        self.clear();
        self.status()
    }

    fn valid(&self, snapshot: &Snapshot) -> bool {
        Instant::now() < snapshot.expires
            && self
                .hotkey
                .as_ref()
                .is_some_and(|h| h.current(snapshot.serial))
    }

    fn poll(&mut self) -> Result<Value> {
        let Some(hotkey) = self.hotkey.as_ref() else {
            return Ok(json!({"event":"off"}));
        };
        if !hotkey.running() {
            self.hotkey = None;
            self.clear();
            return Ok(json!({"event":"off"}));
        }
        if let Some(trigger) = hotkey.take() {
            self.clear();
            if trigger.at.elapsed() >= Duration::from_secs(180) {
                return Ok(json!({"event":"expired"}));
            }
            let mut snapshot = Snapshot::inspect(&Windows, trigger.handle, trigger.serial)?;
            snapshot.expires = trigger.at + Duration::from_secs(180);
            if self.valid(&snapshot) {
                self.snapshot = Some(snapshot);
                return Ok(json!({"event":"snapshot","generation":self.generation}));
            }
            return Ok(json!({"event":"expired"}));
        }
        if self.snapshot.as_ref().is_some_and(|s| !self.valid(s)) {
            self.clear();
            return Ok(json!({"event":"expired"}));
        }
        let seconds = self.snapshot.as_ref().map(|s| {
            s.expires
                .saturating_duration_since(Instant::now())
                .as_secs()
        });
        Ok(json!({"event":"none","remaining":seconds}))
    }

    fn current(&self, request: &Value) -> Result<&Snapshot> {
        self.snapshot
            .as_ref()
            .filter(|s| request["generation"] == self.generation && self.valid(s))
            .context("This menu expired or changed. Press your shortcut again.")
    }

    fn act(&mut self, request: &Value) -> Result<Value> {
        let index = if request["op"] == "invoke" {
            ensure!(
                request["confirmed"] == true,
                "Review the selected command first."
            );
            Some(
                request["index"]
                    .as_u64()
                    .context("Choose a command.")?
                    .try_into()?,
            )
        } else {
            None
        };
        let snapshot = self.current(request)?;
        let hotkey = self.hotkey.as_ref().context("Shortcut disabled.")?;
        let result = snapshot.act(&Windows, hotkey.owner, index, || {
            hotkey.current(snapshot.serial)
        });
        self.clear();
        result?;
        Ok(json!(true))
    }

    pub fn handle(&mut self, request: &Value) -> Result<Value> {
        match request["op"].as_str().unwrap_or_default() {
            "settings" => self.status(),
            "enable" => self.register(request),
            "disable" => {
                self.hotkey = None;
                self.clear();
                self.status()
            }
            "filter" => {
                let mut prefs = self.settings()?;
                prefs.ready_only = request["ready"]
                    .as_bool()
                    .context("Choose Ready only or all commands.")?;
                self.save(prefs)?;
                self.status()
            }
            "poll" => self.poll(),
            "clear" => {
                if let Some(hotkey) = &self.hotkey {
                    hotkey.take();
                }
                self.clear();
                Ok(json!(true))
            }
            "search" | "refresh" => {
                let ready = self.settings()?.ready_only;
                if request["op"] == "refresh" {
                    let fresh = self.current(request)?.refresh(&Windows);
                    self.clear();
                    let fresh = fresh?;
                    ensure!(
                        self.valid(&fresh),
                        "The shortcut was pressed in another window."
                    );
                    self.snapshot = Some(fresh);
                } else {
                    self.current(request)?;
                }
                let snapshot = self.snapshot.as_ref().context("No snapshot available.")?;
                Ok(results(snapshot, self.generation, request, ready))
            }
            "return" | "invoke" => self.act(request),
            _ => bail!("Unknown command picker action."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_and_filtering_settings_cannot_capture_or_invoke() -> Result<()> {
        let mut engine = Engine {
            prefs: Some(Settings::default()),
            ..Engine::default()
        };
        assert_eq!(engine.handle(&json!({"op":"settings"}))?["enabled"], false);
        assert_eq!(engine.handle(&json!({"op":"poll"}))?["event"], "off");
        assert!(
            engine
                .handle(&json!({"op":"enable","requested":false}))
                .is_err()
        );
        assert_eq!(
            engine
                .handle(&json!({"op":"enable","requested":true}))
                .unwrap_err()
                .to_string(),
            "Enable the shortcut manually."
        );
        assert!(
            engine
                .handle(&json!({"op":"invoke","generation":0,"index":0}))
                .is_err()
        );
        assert!(
            engine
                .handle(&json!({"op":"search","query":"find"}))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn only_supported_chords_reach_registration() {
        for pair in [(1, "Q"), (3, "Ctrl"), (6, "2"), (7, "a")] {
            assert!(chord(&json!({"modifiers":pair.0,"letter":pair.1})).is_err());
        }
        assert_eq!(
            chord(&json!({"modifiers":7,"letter":"P"})).unwrap().label(),
            "Ctrl+Alt+Shift+P"
        );
    }
}
