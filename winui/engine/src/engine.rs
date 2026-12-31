use crate::menu::{self, Command, Source, Status};
use anyhow::{Context, Result, ensure};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub handle: isize,
    pub pid: u32,
    pub tid: u32,
    pub created: u64,
    pub app: String,
    pub class: String,
    pub menu: isize,
}

pub trait Platform: Source {
    fn identify(&self, handle: isize) -> Result<Window, String>;
    fn foreground(&self) -> isize;
    fn focus(&self, handle: isize) -> Result<(), String>;
    fn dispatch(&self, window: &Window, id: u32) -> Result<(), String>;
}

pub struct Snapshot {
    pub target: Window,
    pub commands: Vec<Command>,
    pub serial: u64,
    pub expires: Instant,
}

const CHANGED: &str = "The window or menu changed. Focus the app and press the shortcut again.";
const CANCELLED: &str = "Focus changed or the snapshot expired. No command sent.";

impl Snapshot {
    pub fn inspect(api: &impl Platform, handle: isize, serial: u64) -> Result<Self> {
        let window = api.identify(handle).map_err(anyhow::Error::msg)?;
        let commands = menu::scan(api, window.menu).map_err(anyhow::Error::msg)?;
        ensure!(
            window == api.identify(handle).map_err(anyhow::Error::msg)?,
            CHANGED
        );
        Ok(Self {
            target: window,
            commands,
            serial,
            expires: Instant::now() + Duration::from_secs(180),
        })
    }

    pub fn refresh(&self, api: &impl Platform) -> Result<Self> {
        let mut fresh = Self::inspect(api, self.target.handle, self.serial)?;
        ensure!(fresh.target == self.target, CHANGED);
        fresh.expires = self.expires;
        Ok(fresh)
    }

    fn verify(&self, api: &impl Platform, command: Option<&Command>) -> Result<()> {
        let same = || -> Result<()> {
            ensure!(
                api.identify(self.target.handle)
                    .map_err(anyhow::Error::msg)?
                    == self.target,
                CHANGED
            );
            Ok(())
        };
        same()?;
        if let Some(command) = command {
            ensure!(
                command.status == Status::Ready,
                "Only a Ready command may be invoked."
            );
            let fresh = menu::scan(api, self.target.menu).map_err(anyhow::Error::msg)?;
            ensure!(fresh.contains(command), CHANGED);
            same()?;
        }
        Ok(())
    }

    pub fn act(
        &self,
        api: &impl Platform,
        own: isize,
        index: Option<usize>,
        current: impl Fn() -> bool,
    ) -> Result<()> {
        let chosen = index
            .map(|i| self.commands.get(i).context("Select a command."))
            .transpose()?;
        let valid = || current() && Instant::now() < self.expires;
        ensure!(valid(), CANCELLED);
        self.verify(api, chosen)?;
        ensure!(
            own != 0 && own != self.target.handle && api.foreground() == own && valid(),
            CANCELLED
        );
        api.focus(self.target.handle).map_err(anyhow::Error::msg)?;
        if let Some(command) = chosen {
            // Activation can rebuild menus, change an ID, or disable a previously Ready item.
            self.verify(api, Some(command))?;
            ensure!(api.foreground() == self.target.handle && valid(), CANCELLED);
            api.dispatch(&self.target, command.id)
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Entry, Menu};
    use std::cell::Cell;

    #[derive(Default)]
    struct Fixture {
        active: Cell<isize>,
        sent: Cell<Option<u32>>,
        disable_after_focus: bool,
        duplicate: Cell<bool>,
    }

    impl Source for Fixture {
        fn read(&self, menu: isize, _: usize) -> Result<Menu, String> {
            let mut entries = if menu == 1 {
                vec![Entry {
                    caption: Some("Edit".into()),
                    submenu: Some(2),
                    ..Entry::default()
                }]
            } else {
                vec![
                    Entry {
                        id: 7,
                        caption: Some("&Find…\tCtrl+F".into()),
                        disabled: self.disable_after_focus && self.active.get() == 2,
                        ..Entry::default()
                    },
                    Entry {
                        id: 8,
                        caption: Some("Delete".into()),
                        ..Entry::default()
                    },
                    Entry {
                        id: 9,
                        caption: Some("Recent Files".into()),
                        ..Entry::default()
                    },
                ]
            };
            if self.duplicate.get() && menu == 2 {
                entries.push(Entry {
                    id: 0x10007,
                    ..Entry::default()
                });
            }
            Ok(Menu {
                entries,
                ..Menu::default()
            })
        }
    }
    impl Platform for Fixture {
        fn identify(&self, handle: isize) -> Result<Window, String> {
            Ok(Window {
                handle,
                app: "fixture.exe".into(),
                class: "Document".into(),
                menu: 1,
                pid: 3,
                tid: 4,
                created: 5,
            })
        }
        fn foreground(&self) -> isize {
            self.active.get()
        }
        fn focus(&self, handle: isize) -> Result<(), String> {
            self.active.set(handle);
            Ok(())
        }
        fn dispatch(&self, _: &Window, id: u32) -> Result<(), String> {
            self.sent.set(Some(id));
            Ok(())
        }
    }

    #[test]
    fn refresh_never_extends_the_user_requested_snapshot() -> Result<()> {
        let api = Fixture::default();
        let mut menu = Snapshot::inspect(&api, 2, 1)?;
        menu.expires = Instant::now() + Duration::from_secs(10);
        assert_eq!(menu.refresh(&api)?.expires, menu.expires);
        Ok(())
    }

    #[test]
    fn filters_private_and_browse_only_labels_and_invokes_only_explicit_ready_row() -> Result<()> {
        let api = Fixture::default();
        api.active.set(1);
        let menu = Snapshot::inspect(&api, 2, 1)?;
        assert_eq!(menu.commands.len(), 2);
        assert_eq!(menu::filter(&menu.commands, "Edit > ctrl+f", true), [0]);
        assert!(menu.act(&api, 1, Some(1), || true).is_err());
        assert_eq!(api.sent.get(), None);
        menu.act(&api, 1, Some(0), || true)?;
        assert_eq!(api.sent.get(), Some(7));
        Ok(())
    }

    #[test]
    fn stale_duplicate_disabled_or_expired_commands_never_dispatch() -> Result<()> {
        let api = Fixture {
            disable_after_focus: true,
            ..Fixture::default()
        };
        api.active.set(1);
        let mut menu = Snapshot::inspect(&api, 2, 1)?;
        assert!(menu.act(&api, 1, Some(0), || false).is_err());
        api.duplicate.set(true);
        assert!(menu.act(&api, 1, Some(0), || true).is_err());
        api.duplicate.set(false);
        assert_eq!(api.active.get(), 1);
        assert!(menu.act(&api, 1, Some(0), || true).is_err());
        assert_eq!(api.active.get(), 2);
        api.active.set(1);
        menu.expires = Instant::now();
        assert!(menu.act(&api, 1, None, || true).is_err());
        assert_eq!(api.active.get(), 1);
        assert_eq!(api.sent.get(), None);
        Ok(())
    }
}
