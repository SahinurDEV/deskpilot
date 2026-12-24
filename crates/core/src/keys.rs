//! Keyboard shortcuts in text form, such as `ctrl+shift+s`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    /// F1 to F24.
    F(u8),
    Ctrl,
    Alt,
    Shift,
    Win,
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    CapsLock,
    PrintScreen,
    Menu,
}

impl Key {
    pub fn is_modifier(self) -> bool {
        matches!(self, Self::Ctrl | Self::Alt | Self::Shift | Self::Win)
    }

    fn parse(name: &str) -> Option<Self> {
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return (!c.is_control() && !c.is_whitespace())
                .then(|| Self::Char(c.to_lowercase().next().unwrap_or(c)));
        }
        let key = match name.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Self::Ctrl,
            "alt" => Self::Alt,
            "shift" => Self::Shift,
            "win" | "super" | "meta" | "cmd" => Self::Win,
            "enter" | "return" => Self::Enter,
            "esc" | "escape" => Self::Escape,
            "tab" => Self::Tab,
            "space" => Self::Space,
            "backspace" => Self::Backspace,
            "del" | "delete" => Self::Delete,
            "ins" | "insert" => Self::Insert,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" | "pgup" => Self::PageUp,
            "pagedown" | "pgdn" => Self::PageDown,
            "left" => Self::Left,
            "right" => Self::Right,
            "up" => Self::Up,
            "down" => Self::Down,
            "capslock" => Self::CapsLock,
            "printscreen" => Self::PrintScreen,
            "menu" | "apps" => Self::Menu,
            "plus" => Self::Char('+'),
            other => {
                let number = other.strip_prefix('f')?.parse().ok()?;
                return (1..=24).contains(&number).then_some(Self::F(number));
            }
        };
        Some(key)
    }
}

/// Modifiers held while one key is pressed. A lone modifier is allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub modifiers: Vec<Key>,
    pub key: Key,
}

impl Chord {
    pub fn parse(text: &str) -> Result<Self, String> {
        // "ctrl++" means ctrl and the plus key.
        let text = text.replace("++", "+plus");
        let mut keys = Vec::new();
        for part in text.split('+') {
            let key = Key::parse(part.trim()).ok_or_else(|| format!("unknown key \"{part}\""))?;
            keys.push(key);
        }
        let key = keys.pop().ok_or("no key given")?;
        if let Some(wrong) = keys.iter().find(|k| !k.is_modifier()) {
            return Err(format!(
                "{wrong:?} is not a modifier; separate keys with spaces"
            ));
        }
        Ok(Self {
            modifiers: keys,
            key,
        })
    }

    /// Parses chords separated by spaces, pressed one after the other.
    pub fn parse_sequence(text: &str) -> Result<Vec<Self>, String> {
        let chords: Vec<Self> = text
            .split_whitespace()
            .map(Self::parse)
            .collect::<Result<_, _>>()?;
        if chords.is_empty() {
            return Err("no key given".into());
        }
        Ok(chords)
    }

    pub fn has(&self, modifier: Key) -> bool {
        self.modifiers.contains(&modifier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(modifiers: &[Key], key: Key) -> Chord {
        Chord {
            modifiers: modifiers.to_vec(),
            key,
        }
    }

    #[test]
    fn parses_chords_and_sequences() {
        assert_eq!(
            Chord::parse("Ctrl+Shift+S"),
            Ok(chord(&[Key::Ctrl, Key::Shift], Key::Char('s')))
        );
        assert_eq!(
            Chord::parse_sequence("ctrl+k f12 enter"),
            Ok(vec![
                chord(&[Key::Ctrl], Key::Char('k')),
                chord(&[], Key::F(12)),
                chord(&[], Key::Enter)
            ])
        );
        assert_eq!(
            Chord::parse("ctrl++"),
            Ok(chord(&[Key::Ctrl], Key::Char('+')))
        );
        assert_eq!(Chord::parse("win"), Ok(chord(&[], Key::Win)));
    }

    #[test]
    fn rejects_nonsense() {
        for bad in ["", "ctrl+", "f25", "f0", "hello", "a+b", "ctrl+enter+x"] {
            assert!(Chord::parse_sequence(bad).is_err(), "{bad:?}");
        }
    }
}
