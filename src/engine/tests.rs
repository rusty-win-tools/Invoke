use super::*;
use crate::menu::{Entry, Menu, filter};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

const OWN: isize = 99;

fn item(caption: &str, id: u32) -> Entry {
    Entry {
        caption: Some(caption.into()),
        id,
        ..Entry::default()
    }
}

fn submenu(name: &str, child: isize) -> Entry {
    Entry {
        submenu: Some(child),
        ..item(name, 0)
    }
}

fn menu(entries: Vec<Entry>) -> Menu {
    Menu {
        entries,
        by_position: false,
    }
}

struct Fixture {
    target: Window,
    menus: RefCell<HashMap<isize, Menu>>,
    active: Cell<isize>,
    sent: RefCell<Vec<(isize, u32)>>,
    change_on_focus: bool,
}

impl Fixture {
    fn new() -> Self {
        let menus = HashMap::from([
            (
                1,
                menu(vec![
                    submenu("&Edit", 2),
                    submenu("View", 3),
                    submenu("Recent files", 5),
                ]),
            ),
            (
                2,
                menu(vec![
                    item("&Find…\tCtrl + F", 101),
                    item("Find &Next\tF3", 102),
                    item("Delete\tDel", 103),
                    Entry {
                        disabled: true,
                        ..item("&Select All\tCtrl+A", 104)
                    },
                    item("A && B", 105),
                    Entry::default(),
                    item("Überblick", 106),
                ]),
            ),
            (
                3,
                menu(vec![
                    submenu("Zoom", 4),
                    Entry {
                        checked: true,
                        ..item("Status Bar", 201)
                    },
                ]),
            ),
            (
                4,
                menu(vec![
                    item("Zoom &In\tCtrl++", 301),
                    item("Zoom Out\tCtrl+-", 302),
                ]),
            ),
            (5, menu(vec![item("Fixture document", 401)])),
        ]);
        Self {
            target: Window {
                handle: 77,
                pid: 11,
                tid: 12,
                created: 333,
                app: "fixture.exe".into(),
                class: "Document".into(),
                menu: 1,
            },
            menus: RefCell::new(menus),
            active: Cell::new(OWN),
            sent: RefCell::new(Vec::new()),
            change_on_focus: false,
        }
    }

    fn capture(&self) -> Catalog {
        let Reply::Catalog(catalog) =
            perform(self, OWN, Request::Inspect(self.target.handle), || true).unwrap()
        else {
            panic!()
        };
        catalog
    }

    fn invoke(&self, command: Command) -> ResultMessage {
        perform(
            self,
            OWN,
            Request::Invoke(self.target.clone(), command),
            || true,
        )
    }
}

impl Source for Fixture {
    fn read(&self, handle: isize, _: usize) -> Result<Menu, String> {
        self.menus
            .borrow()
            .get(&handle)
            .cloned()
            .ok_or("Invalid menu".into())
    }
}

impl Platform for Fixture {
    fn identify(&self, handle: isize) -> Result<Window, String> {
        if handle != self.target.handle {
            return Err("Invalid window".into());
        }
        Ok(self.target.clone())
    }
    fn foreground(&self) -> isize {
        self.active.get()
    }
    fn focus(&self, handle: isize) -> Result<(), String> {
        self.active.set(handle);
        if self.change_on_focus {
            self.menus.borrow_mut().get_mut(&2).unwrap().entries[0].disabled = true;
        }
        Ok(())
    }
    fn dispatch(&self, window: &Window, id: u32) -> Result<(), String> {
        self.sent.borrow_mut().push((window.handle, id));
        Ok(())
    }
}

#[test]
fn reads_nested_labels_accelerators_and_state_without_acting() {
    let api = Fixture::new();
    let list = api.capture().commands;
    assert_eq!(list[0].name, "Find…");
    assert_eq!(list[0].shortcut, "Ctrl + F");
    assert_eq!(list[4].name, "A & B");
    assert_eq!(list[6].path, "View  ›  Zoom  ›  Zoom In");
    assert!(list[8].checked);
    assert_eq!(list.len(), 9);
    assert_eq!(filter(&list, "View > IN ctrl++", false), vec![6]);
    assert_eq!(filter(&list, "ctrl+F", true), vec![0]);
    assert_eq!(filter(&list, "ÜBER", false), vec![5]);
    assert_eq!(filter(&list, "edit", true), vec![0, 1]);
    assert!(filter(&list, "document", false).is_empty());
    assert_eq!(api.active.get(), OWN);
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn only_explicit_ready_selection_runs_and_return_only_switches() {
    let api = Fixture::new();
    let list = api.capture().commands;
    for i in [2, 3, 4, 5] {
        assert!(api.invoke(list[i].clone()).is_err());
    }
    assert!(api.sent.borrow().is_empty());
    assert_eq!(api.active.get(), OWN);
    perform(&api, OWN, Request::Return(api.target.clone()), || true).unwrap();
    assert_eq!(api.active.get(), api.target.handle);
    assert!(api.sent.borrow().is_empty());
    api.active.set(OWN);
    assert!(matches!(api.invoke(list[6].clone()), Ok(Reply::Sent)));
    assert_eq!(api.sent.borrow().as_slice(), &[(77, 301)]);
}

#[test]
fn disabled_parents_positional_menus_and_aliases_are_not_invokable() {
    let api = Fixture::new();
    {
        let mut menus = api.menus.borrow_mut();
        menus.get_mut(&1).unwrap().entries[1].disabled = true;
        menus.get_mut(&5).unwrap().entries.push(Entry {
            id: 0x10065,
            ..Default::default()
        });
        menus.get_mut(&2).unwrap().entries[1].id = 0xf060;
    }
    let list = api.capture().commands;
    assert_eq!(list[0].status, Status::Duplicate);
    assert_eq!(list[1].status, Status::UnsupportedId);
    assert_eq!(list[6].status, Status::Disabled);
    api.menus.borrow_mut().get_mut(&2).unwrap().by_position = true;
    assert_eq!(api.capture().commands[0].status, Status::Positional);
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn another_id_with_the_same_visible_path_blocks_a_previous_selection() {
    let api = Fixture::new();
    let chosen = api.capture().commands[0].clone();
    api.menus
        .borrow_mut()
        .get_mut(&2)
        .unwrap()
        .entries
        .push(item("Find...\tCtrl+F", 777));
    assert_eq!(api.capture().commands[0].status, Status::Duplicate);
    assert!(api.invoke(chosen).is_err());
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn labels_in_an_untrusted_context_or_with_mismatched_shortcuts_are_browse_only() {
    let api = Fixture::new();
    api.menus.borrow_mut().get_mut(&2).unwrap().entries[0] = item("&Find...\tAlt+F4", 101);
    assert_eq!(api.capture().commands[0].status, Status::Browse);
    api.menus.borrow_mut().get_mut(&1).unwrap().entries[0] = submenu("Execute", 2);
    let list = api.capture().commands;
    assert_eq!(list[1].status, Status::Browse);
    assert!(api.invoke(list[1].clone()).is_err());
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn stale_pids_labels_positions_and_state_changes_cancel_the_request() {
    let mut api = Fixture::new();
    let original = api.capture().commands[0].clone();
    let previous = api.target.clone();
    api.target.created += 1;
    assert!(
        perform(
            &api,
            OWN,
            Request::Invoke(previous, original.clone()),
            || true
        )
        .is_err()
    );
    api.menus.borrow_mut().get_mut(&2).unwrap().entries[0] = item("Find Previous", 101);
    assert!(api.invoke(original).is_err());
    let before_move = api.capture().commands[0].clone();
    api.menus
        .borrow_mut()
        .get_mut(&2)
        .unwrap()
        .entries
        .swap(0, 1);
    assert!(api.invoke(before_move).is_err());
    let before_focus = api.capture().commands[0].clone();
    api.change_on_focus = true;
    assert!(api.invoke(before_focus).is_err());
    assert_eq!(api.active.get(), api.target.handle);
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn expired_or_superseded_requests_do_not_switch_focus() {
    let api = Fixture::new();
    let chosen = api.capture().commands[0].clone();
    let request = Request::Invoke(api.target.clone(), chosen.clone());
    assert!(perform(&api, OWN, request, || false).is_err());
    assert_eq!(api.active.get(), OWN);
    api.active.set(313);
    assert!(api.invoke(chosen).is_err());
    assert_eq!(api.active.get(), 313);
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn missing_menu_is_empty_and_malformed_trees_fail_without_partial_results() {
    let mut api = Fixture::new();
    api.target.menu = 0;
    assert!(api.capture().commands.is_empty());
    api.menus
        .borrow_mut()
        .get_mut(&4)
        .unwrap()
        .entries
        .push(submenu("Cycle", 3));
    assert!(menu::scan(&api, 1).is_err());
    api.menus
        .borrow_mut()
        .insert(4, menu(vec![item("Overflow", 99); 2049]));
    assert!(menu::scan(&api, 1).is_err());
    assert!(api.sent.borrow().is_empty());
}

#[test]
fn picker_typing_and_navigation_only_request_a_command_on_enter() {
    use crate::picker::{Intent, Picker};
    use pulse_ui::{Palette, egui::*};
    let api = Fixture::new();
    let mut picker = Picker::new(api.capture(), String::new(), false);
    let ctx = Context::default();
    let mut fonts = FontDefinitions::default();
    for family in ["Semibold", "Glyphs"] {
        fonts.families.insert(
            FontFamily::Name(family.into()),
            fonts.families[&FontFamily::Proportional].clone(),
        );
    }
    ctx.set_fonts(fonts);
    let mut ready = false;
    let mut frame = |events| {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 480.))),
            events,
            ..Default::default()
        };
        let mut intent = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                intent = picker.show(ui, Palette::new(false, "Invoke"), &mut ready);
            });
        });
        intent
    };
    let key = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    assert!(frame(vec![]).is_none());
    assert!(frame(vec![Event::Text("find".into())]).is_none());
    assert!(frame(vec![key(Key::ArrowDown, true)]).is_none());
    let action = frame(vec![key(Key::ArrowDown, false), key(Key::Enter, true)]);
    let Some(Intent::Request(request)) = action else {
        panic!()
    };
    assert!(api.sent.borrow().is_empty());
    assert!(matches!(
        perform(&api, OWN, *request, || true),
        Ok(Reply::Sent)
    ));
    assert_eq!(api.sent.borrow().as_slice(), &[(77, 102)]);
}
