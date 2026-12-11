use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    virtual_key: u8,
}

impl Shortcut {
    pub fn from_virtual_key(key: u32, ctrl: bool, alt: bool, shift: bool) -> Option<Self> {
        let virtual_key = u8::try_from(key).ok()?;
        if (ctrl || alt) && matches!(virtual_key, b'A'..=b'Z' | b'0'..=b'9' | 0x70..=0x7a) {
            return Some(Self {
                ctrl,
                alt,
                shift,
                virtual_key,
            });
        }
        None
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (modifiers, key) = text.rsplit_once('+')?;
        let mut shortcut = Self {
            ctrl: false,
            alt: false,
            shift: false,
            virtual_key: parse_key(key.trim())?,
        };
        for modifier in modifiers.split('+') {
            match modifier.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "control" if !shortcut.ctrl => shortcut.ctrl = true,
                "alt" if !shortcut.alt => shortcut.alt = true,
                "shift" if !shortcut.shift => shortcut.shift = true,
                _ => return None,
            }
        }
        (shortcut.ctrl || shortcut.alt).then_some(shortcut)
    }

    pub fn virtual_key(self) -> u32 {
        u32::from(self.virtual_key)
    }
}

fn parse_key(key: &str) -> Option<u8> {
    let key = key.to_ascii_uppercase();
    match key.as_bytes() {
        [value @ (b'A'..=b'Z' | b'0'..=b'9')] => Some(*value),
        _ => {
            let number = key.strip_prefix('F')?.parse::<u8>().ok()?;
            (1..=11).contains(&number).then(|| 0x70 + number - 1)
        }
    }
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            ctrl: true,
            alt: false,
            shift: true,
            virtual_key: b'J',
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            formatter.write_str("Ctrl+")?;
        }
        if self.alt {
            formatter.write_str("Alt+")?;
        }
        if self.shift {
            formatter.write_str("Shift+")?;
        }
        match self.virtual_key {
            key @ 0x70..=0x7a => write!(formatter, "F{}", key - 0x70 + 1),
            key => write!(formatter, "{}", char::from(key)),
        }
    }
}

impl Serialize for Shortcut {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Shortcut {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(Self::parse(&text).unwrap_or_default())
    }
}
