use pulse_ui::native::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};
use std::{fs, io, path::Path};

pub const MODIFIERS: [(u32, &str); 3] = [
    (MOD_CONTROL | MOD_ALT, "Ctrl+Alt"),
    (MOD_CONTROL | MOD_SHIFT, "Ctrl+Shift"),
    (MOD_CONTROL | MOD_ALT | MOD_SHIFT, "Ctrl+Alt+Shift"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub modifiers: u32,
    pub key: u8,
}

impl Default for Chord {
    fn default() -> Self {
        Self {
            modifiers: MOD_CONTROL | MOD_ALT,
            key: b'J',
        }
    }
}

impl Chord {
    pub fn label(self) -> String {
        let modifiers = MODIFIERS
            .iter()
            .find(|(value, _)| *value == self.modifiers)
            .unwrap()
            .1;
        format!("{modifiers}+{}", char::from(self.key))
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Settings {
    pub chord: Chord,
    pub enabled: bool,
    pub ready_only: bool,
}

impl Settings {
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        if let &[b'I', 1, modifiers, key, enabled, ready_only] = bytes
            && MODIFIERS
                .iter()
                .any(|(mask, _)| *mask == u32::from(modifiers))
            && key.is_ascii_uppercase()
            && enabled <= 1
            && ready_only <= 1
        {
            return Ok(Self {
                chord: Chord {
                    modifiers: modifiers.into(),
                    key,
                },
                enabled: enabled != 0,
                ready_only: ready_only != 0,
            });
        }
        Err(io::Error::other(
            "Unknown shortcut preferences. A fresh selection is required.",
        ))
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("shortcut");
        match fs::metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
            Ok(meta) if meta.len() != 6 => Err(io::Error::other("Invalid shortcut preferences.")),
            Ok(_) => Self::decode(&fs::read(path)?),
        }
    }

    pub fn encode(&self) -> [u8; 6] {
        [
            b'I',
            1,
            self.chord.modifiers as u8,
            self.chord.key,
            self.enabled as u8,
            self.ready_only as u8,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_hotkey_requires_known_modifier_pair_letter_and_valid_flags() {
        let prefs = Settings {
            chord: Chord {
                modifiers: MOD_CONTROL | MOD_SHIFT,
                key: b'W',
            },
            enabled: true,
            ready_only: true,
        };
        assert_eq!(Settings::decode(&prefs.encode()).unwrap(), prefs);
        for (index, replacement) in [(1, 2), (2, 0), (3, 0x0d), (4, 2), (5, 255)] {
            let mut invalid = prefs.encode();
            invalid[index] = replacement;
            assert!(Settings::decode(&invalid).is_err());
        }
    }
}
