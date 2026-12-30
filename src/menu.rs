use std::collections::HashMap;

const MAX_DEPTH: usize = 10;
const MAX_ITEMS: usize = 2048;
pub const TOO_LARGE: &str = "This menu is too large or deeply nested to check safely.";

#[derive(Clone, Default)]
pub struct Entry {
    pub id: u32,
    pub caption: Option<String>,
    pub submenu: Option<isize>,
    pub disabled: bool,
    pub checked: bool,
}

#[derive(Clone, Default)]
pub struct Menu {
    pub by_position: bool,
    pub entries: Vec<Entry>,
}

pub trait Source {
    fn read(&self, menu: isize, remaining: usize) -> Result<Menu, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Disabled,
    Browse,
    UnsupportedId,
    Duplicate,
    Positional,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Disabled => "Disabled",
            Self::Browse => "Browse only",
            Self::UnsupportedId | Self::Positional => "Unsupported",
            Self::Duplicate => "Ambiguous",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Ready => "Invoke switches to this app and requests the menu command.",
            Self::Disabled => "The command or a parent menu is disabled in this app.",
            Self::Browse => "Not on the supported list of ordinary navigation and view actions.",
            Self::UnsupportedId => "The app did not supply a usable ordinary menu ID.",
            Self::Duplicate => {
                "Several entries share this menu path or command ID. Invoke won’t guess."
            }
            Self::Positional => "This app dispatches by menu position rather than command ID.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    handle: isize,
    position: usize,
    caption: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    route: Vec<Part>,
    pub id: u32,
    pub name: String,
    pub path: String,
    pub shortcut: String,
    pub checked: bool,
    pub status: Status,
    search: String,
}

fn parse_caption(raw: &str) -> Option<(String, String)> {
    let (name, shortcut) = raw.split_once(['\t', '\x08']).unwrap_or((raw, ""));
    if shortcut.len() > 80
        || raw.len() > 1024
        || name.chars().chain(shortcut.chars()).any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let mut label = String::new();
    let mut chars = name.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            label.push(ch);
        } else if chars.peek() == Some(&'&') {
            chars.next();
            label.push('&');
        }
    }
    let label = label.trim();
    if label.is_empty() {
        return None;
    }
    Some((label.to_owned(), shortcut.trim().to_owned()))
}

fn hidden(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains(['\\', '@'])
        || lower.contains("://")
        || lower.starts_with("recent")
        || lower.contains("password")
        || lower.contains("credential")
        || matches!(
            lower.as_str(),
            "history"
                | "bookmarks"
                | "favorites"
                | "favourites"
                | "open recent"
                | "account"
                | "accounts"
                | "window"
                | "windows"
                | "system"
                | "security"
        )
}

fn canonical(label: &str) -> String {
    label
        .strip_suffix("...")
        .or_else(|| label.strip_suffix('…'))
        .unwrap_or(label)
        .trim_end()
        .to_ascii_lowercase()
}

fn shortcut_key(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_lowercase()
}

// This is deliberately a positive list of complete paths, never a keyword test.
fn ordinary(path: &[String], shortcut: &str) -> bool {
    let names: Vec<_> = path.iter().map(|s| canonical(s)).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let shortcuts: &[&str] = match names.as_slice() {
        ["edit" | "search", "find"] => &["ctrl+f"],
        ["edit" | "search", "find next"] => &["f3", "ctrl+g"],
        ["edit" | "search", "find previous"] => &["shift+f3", "ctrl+shift+g"],
        ["edit" | "search", "go to" | "go to line"] => &["ctrl+g"],
        ["edit", "select all"] => &["ctrl+a"],
        ["view", "zoom in"] | ["view", "zoom", "zoom in"] => {
            &["ctrl++", "ctrl+=", "ctrl+plus", "ctrl+num+"]
        }
        ["view", "zoom out"] | ["view", "zoom", "zoom out"] => {
            &["ctrl+-", "ctrl+minus", "ctrl+num-"]
        }
        ["view", "reset zoom" | "actual size" | "100%"]
        | [
            "view",
            "zoom",
            "reset zoom" | "restore default zoom" | "actual size" | "100%",
        ] => &["ctrl+0", "ctrl+num0"],
        ["view" | "format", "word wrap"] => &["alt+z"],
        [
            "view",
            "status bar" | "line numbers" | "show line numbers" | "show whitespace",
        ]
        | ["view", "show", "status bar" | "line numbers" | "whitespace"] => &[],
        _ => return false,
    };
    shortcut.is_empty() || shortcuts.contains(&shortcut_key(shortcut).as_str())
}

#[derive(Clone, Copy)]
struct Context {
    hidden: bool,
    disabled: bool,
    positional: bool,
}

struct Scan<'a, S> {
    source: &'a S,
    remaining: usize,
    route: Vec<Part>,
    path: Vec<String>,
    counts: HashMap<u16, usize>,
    commands: Vec<Command>,
}

impl<S: Source> Scan<'_, S> {
    fn walk(&mut self, handle: isize, context: Context) -> Result<(), String> {
        if self.route.len() >= MAX_DEPTH || self.route.iter().any(|p| p.handle == handle) {
            return Err(TOO_LARGE.into());
        }
        let menu = self.source.read(handle, self.remaining)?;
        self.remaining = self
            .remaining
            .checked_sub(menu.entries.len())
            .ok_or(TOO_LARGE)?;
        for (position, entry) in menu.entries.into_iter().enumerate() {
            let caption = entry.caption.unwrap_or_default();
            let (label, shortcut) = parse_caption(&caption).unwrap_or_default();
            let state = Context {
                hidden: context.hidden || label.is_empty() || hidden(&label) || hidden(&shortcut),
                disabled: context.disabled || entry.disabled,
                positional: context.positional || menu.by_position,
            };
            self.route.push(Part {
                handle,
                position,
                caption,
            });
            self.path.push(label);
            if let Some(child) = entry.submenu {
                self.walk(child, state)?;
            } else {
                // Even hidden and owner-drawn entries can share the low word of WM_COMMAND.
                *self.counts.entry(entry.id as u16).or_default() += 1;
                if !state.hidden {
                    let status = if state.disabled {
                        Status::Disabled
                    } else if !(1..0xf000).contains(&entry.id) {
                        Status::UnsupportedId
                    } else if state.positional {
                        Status::Positional
                    } else if !ordinary(&self.path, &shortcut) {
                        Status::Browse
                    } else {
                        Status::Ready
                    };
                    let path = self.path.join("  ›  ");
                    let search = format!(
                        "{} {} {}",
                        self.path.join(" ").to_lowercase(),
                        shortcut.to_lowercase(),
                        shortcut_key(&shortcut)
                    );
                    self.commands.push(Command {
                        route: self.route.clone(),
                        id: entry.id,
                        name: self.path.last().unwrap().clone(),
                        path,
                        shortcut,
                        checked: entry.checked,
                        status,
                        search,
                    });
                }
            }
            self.path.pop();
            self.route.pop();
        }
        Ok(())
    }
}

pub fn scan(source: &impl Source, root: isize) -> Result<Vec<Command>, String> {
    if root == 0 {
        return Ok(Vec::new());
    }
    let mut scan = Scan {
        source,
        remaining: MAX_ITEMS,
        route: Vec::new(),
        path: Vec::new(),
        counts: HashMap::new(),
        commands: Vec::new(),
    };
    scan.walk(
        root,
        Context {
            hidden: false,
            disabled: false,
            positional: false,
        },
    )?;
    let mut paths = HashMap::new();
    for command in &scan.commands {
        *paths.entry(canonical(&command.path)).or_insert(0) += 1;
    }
    for command in &mut scan.commands {
        if command.status == Status::Ready
            && (scan.counts[&(command.id as u16)] != 1 || paths[&canonical(&command.path)] != 1)
        {
            command.status = Status::Duplicate;
        }
    }
    Ok(scan.commands)
}

pub fn filter(commands: &[Command], query: &str, ready_only: bool) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let terms: Vec<_> = query
        .split(|c: char| c.is_whitespace() || matches!(c, '>' | '›'))
        .filter(|s| !s.is_empty())
        .collect();
    let mut found: Vec<_> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            if ready_only && c.status != Status::Ready
                || !terms.iter().all(|word| c.search.contains(word))
            {
                return None;
            }
            let name = c.name.to_lowercase();
            let rank = if terms.is_empty() || name == query || shortcut_key(&c.shortcut) == query {
                0
            } else if name.starts_with(&query) {
                1
            } else if name.contains(&query) {
                2
            } else {
                3
            };
            Some((rank, i))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, index)| index).collect()
}
