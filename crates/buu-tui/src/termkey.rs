//! The bytes that a terminal sends for a key. The terminal panel writes them to the shell.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A key that shows and hides the terminal panel, such as `ctrl-t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl Binding {
    /// Reads `ctrl-t`, `alt-t`, `ctrl-alt-x` or `f12`: modifiers first, then one
    /// character or a function key, joined with `-`. Letters are case insensitive.
    ///
    /// # Errors
    ///
    /// Returns a message that names the problem when the text is not a key.
    pub fn parse(text: &str) -> Result<Self, String> {
        let lower = text.trim().to_lowercase();
        let mut parts: Vec<&str> = lower.split('-').collect();
        // A `-` as the key, such as `ctrl--`, leaves empty parts at the end.
        let key = if lower.ends_with("--") || lower == "-" {
            parts.truncate(parts.len().saturating_sub(2));
            "-"
        } else {
            parts.pop().unwrap_or_default()
        };
        let mut modifiers = KeyModifiers::NONE;
        for part in parts {
            modifiers |= match part {
                "ctrl" => KeyModifiers::CONTROL,
                "alt" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                other => return Err(format!("\"{text}\": {other:?} is not ctrl, alt or shift")),
            };
        }
        let function = key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|n| (1..=12).contains(n));
        let code = if let Some(n) = function {
            KeyCode::F(n)
        } else {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None)
                    if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    KeyCode::Char(c)
                }
                (Some(_), None) => {
                    return Err(format!(
                        "\"{text}\": a character key needs ctrl or alt, or it could not be typed"
                    ));
                }
                _ => {
                    return Err(format!(
                        "\"{text}\": the key must be one character or f1 to f12, as in ctrl-t"
                    ));
                }
            }
        };
        Ok(Self { code, modifiers })
    }

    /// True when `key` is this binding.
    pub fn matches(&self, key: &KeyEvent) -> bool {
        match (self.code, key.code) {
            (KeyCode::Char(a), KeyCode::Char(b)) => {
                a.eq_ignore_ascii_case(&b)
                    && self.modifiers - KeyModifiers::SHIFT == key.modifiers - KeyModifiers::SHIFT
            }
            (a, b) => a == b && self.modifiers == key.modifiers,
        }
    }
}

/// The bytes for `key`, or `None` for a key that a terminal does not send. `app_cursor`
/// is true when the program asked for application mode of the cursor keys.
pub fn encode(key: KeyEvent, app_cursor: bool) -> Option<Vec<u8>> {
    let KeyEvent {
        code, modifiers, ..
    } = key;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    let alt = modifiers.contains(KeyModifiers::ALT);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    // The parameter of a modified key: 1, plus 1 for Shift, 2 for Alt and 4 for Ctrl.
    let param = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);

    let cursor = |final_byte: char| -> Vec<u8> {
        if param > 1 {
            format!("\x1b[1;{param}{final_byte}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if param > 1 {
            format!("\x1b[{n};{param}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    let function = |n: u8| -> Vec<u8> {
        match n {
            1..=4 if param == 1 => vec![0x1b, b'O', b'O' + n],
            1..=4 => format!("\x1b[1;{param}{}", char::from(b'O' + n)).into_bytes(),
            _ => tilde(match n {
                5 => 15,
                6 => 17,
                7 => 18,
                8 => 19,
                9 => 20,
                10 => 21,
                11 => 23,
                _ => 24,
            }),
        }
    };

    let bytes = match code {
        KeyCode::Char(c) => return encode_char(c, ctrl, alt),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab => b"\t".to_vec(),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        KeyCode::Up => cursor('A'),
        KeyCode::Down => cursor('B'),
        KeyCode::Right => cursor('C'),
        KeyCode::Left => cursor('D'),
        KeyCode::Home => cursor('H'),
        KeyCode::End => cursor('F'),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n @ 1..=12) => function(n),
        _ => return None,
    };
    // Alt before a key without its own modifier form is an escape prefix.
    Some(
        if alt
            && matches!(
                code,
                KeyCode::Enter | KeyCode::Tab | KeyCode::Backspace | KeyCode::Esc
            )
        {
            [&[0x1b][..], &bytes].concat()
        } else {
            bytes
        },
    )
}

/// A character key: the character, a control code with Ctrl, an escape prefix with Alt.
fn encode_char(c: char, ctrl: bool, alt: bool) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    if alt {
        out.push(0x1b);
    }
    if ctrl {
        let code = match c {
            'a'..='z' | 'A'..='Z' => u8::try_from(c.to_ascii_lowercase()).ok()? - b'a' + 1,
            ' ' | '@' | '2' => 0,
            '[' | '3' => 0x1b,
            '\\' | '4' => 0x1c,
            ']' | '5' => 0x1d,
            '^' | '6' => 0x1e,
            '_' | '7' | '/' => 0x1f,
            '?' | '8' => 0x7f,
            _ => return None,
        };
        out.push(code);
    } else {
        let mut buf = [0_u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyEventKind, KeyEventState};

    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }
    fn plain(code: KeyCode) -> Option<Vec<u8>> {
        encode(press(code, KeyModifiers::NONE), false)
    }
    fn with(code: KeyCode, modifiers: KeyModifiers) -> Option<Vec<u8>> {
        encode(press(code, modifiers), false)
    }
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the tests compare it with the Option that `encode` returns"
    )]
    fn bytes(s: &str) -> Option<Vec<u8>> {
        Some(s.as_bytes().to_vec())
    }

    #[test]
    fn letters_and_other_characters_are_utf8() {
        assert_eq!(plain(KeyCode::Char('a')), bytes("a"));
        assert_eq!(plain(KeyCode::Char('Z')), bytes("Z"));
        assert_eq!(plain(KeyCode::Char('é')), bytes("é"));
        assert_eq!(plain(KeyCode::Char('€')), bytes("€"));
        assert_eq!(with(KeyCode::Char('A'), KeyModifiers::SHIFT), bytes("A"));
    }

    #[test]
    fn ctrl_letters_are_control_codes() {
        assert_eq!(
            with(KeyCode::Char('a'), KeyModifiers::CONTROL),
            Some(vec![1])
        );
        assert_eq!(
            with(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Some(vec![3])
        );
        assert_eq!(
            with(KeyCode::Char('d'), KeyModifiers::CONTROL),
            Some(vec![4])
        );
        assert_eq!(
            with(KeyCode::Char('z'), KeyModifiers::CONTROL),
            Some(vec![26])
        );
        assert_eq!(
            with(KeyCode::Char(' '), KeyModifiers::CONTROL),
            Some(vec![0])
        );
        assert_eq!(
            with(KeyCode::Char('['), KeyModifiers::CONTROL),
            Some(vec![0x1b])
        );
        assert_eq!(
            with(KeyCode::Char('\\'), KeyModifiers::CONTROL),
            Some(vec![0x1c])
        );
        assert_eq!(with(KeyCode::Char('1'), KeyModifiers::CONTROL), None);
    }

    #[test]
    fn alt_is_an_escape_prefix() {
        assert_eq!(
            with(KeyCode::Char('b'), KeyModifiers::ALT),
            Some(vec![0x1b, b'b'])
        );
        assert_eq!(
            with(
                KeyCode::Char('f'),
                KeyModifiers::ALT | KeyModifiers::CONTROL
            ),
            Some(vec![0x1b, 6])
        );
        assert_eq!(
            with(KeyCode::Backspace, KeyModifiers::ALT),
            Some(vec![0x1b, 0x7f])
        );
        assert_eq!(
            with(KeyCode::Enter, KeyModifiers::ALT),
            Some(vec![0x1b, b'\r'])
        );
    }

    #[test]
    fn the_simple_keys() {
        assert_eq!(plain(KeyCode::Enter), bytes("\r"));
        assert_eq!(plain(KeyCode::Tab), bytes("\t"));
        assert_eq!(plain(KeyCode::BackTab), bytes("\x1b[Z"));
        assert_eq!(plain(KeyCode::Backspace), Some(vec![0x7f]));
        assert_eq!(plain(KeyCode::Esc), Some(vec![0x1b]));
    }

    #[test]
    fn the_cursor_keys_follow_the_application_mode() {
        assert_eq!(plain(KeyCode::Up), bytes("\x1b[A"));
        assert_eq!(plain(KeyCode::Down), bytes("\x1b[B"));
        assert_eq!(plain(KeyCode::Right), bytes("\x1b[C"));
        assert_eq!(plain(KeyCode::Left), bytes("\x1b[D"));
        assert_eq!(plain(KeyCode::Home), bytes("\x1b[H"));
        assert_eq!(plain(KeyCode::End), bytes("\x1b[F"));
        let app = |code| encode(press(code, KeyModifiers::NONE), true);
        assert_eq!(app(KeyCode::Up), bytes("\x1bOA"));
        assert_eq!(app(KeyCode::Left), bytes("\x1bOD"));
        assert_eq!(app(KeyCode::Home), bytes("\x1bOH"));
    }

    #[test]
    fn a_modifier_goes_into_the_parameter_of_a_cursor_key() {
        assert_eq!(with(KeyCode::Up, KeyModifiers::SHIFT), bytes("\x1b[1;2A"));
        assert_eq!(with(KeyCode::Left, KeyModifiers::ALT), bytes("\x1b[1;3D"));
        assert_eq!(
            with(KeyCode::Right, KeyModifiers::CONTROL),
            bytes("\x1b[1;5C")
        );
        assert_eq!(
            with(KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT),
            bytes("\x1b[1;6C")
        );
        let app = encode(press(KeyCode::Up, KeyModifiers::CONTROL), true);
        assert_eq!(app, bytes("\x1b[1;5A"));
    }

    #[test]
    fn the_editing_keys() {
        assert_eq!(plain(KeyCode::Insert), bytes("\x1b[2~"));
        assert_eq!(plain(KeyCode::Delete), bytes("\x1b[3~"));
        assert_eq!(plain(KeyCode::PageUp), bytes("\x1b[5~"));
        assert_eq!(plain(KeyCode::PageDown), bytes("\x1b[6~"));
        assert_eq!(
            with(KeyCode::Delete, KeyModifiers::CONTROL),
            bytes("\x1b[3;5~")
        );
    }

    #[test]
    fn the_function_keys() {
        assert_eq!(plain(KeyCode::F(1)), bytes("\x1bOP"));
        assert_eq!(plain(KeyCode::F(4)), bytes("\x1bOS"));
        assert_eq!(plain(KeyCode::F(5)), bytes("\x1b[15~"));
        assert_eq!(plain(KeyCode::F(10)), bytes("\x1b[21~"));
        assert_eq!(plain(KeyCode::F(11)), bytes("\x1b[23~"));
        assert_eq!(plain(KeyCode::F(12)), bytes("\x1b[24~"));
        assert_eq!(with(KeyCode::F(1), KeyModifiers::SHIFT), bytes("\x1b[1;2P"));
        assert_eq!(
            with(KeyCode::F(5), KeyModifiers::CONTROL),
            bytes("\x1b[15;5~")
        );
        assert_eq!(plain(KeyCode::F(13)), None);
    }

    #[test]
    fn a_key_that_a_terminal_does_not_send_gives_nothing() {
        assert_eq!(plain(KeyCode::CapsLock), None);
        assert_eq!(plain(KeyCode::Null), None);
    }

    fn binding(text: &str) -> Binding {
        Binding::parse(text).unwrap()
    }

    #[test]
    fn a_binding_reads_modifiers_and_a_key() {
        assert_eq!(
            binding("ctrl-t"),
            Binding {
                code: KeyCode::Char('t'),
                modifiers: KeyModifiers::CONTROL
            }
        );
        assert_eq!(binding("CTRL-T"), binding("ctrl-t"));
        assert_eq!(
            binding("ctrl-alt-x").modifiers,
            KeyModifiers::CONTROL | KeyModifiers::ALT
        );
        assert_eq!(binding("alt-t").modifiers, KeyModifiers::ALT);
        assert_eq!(binding("f12").code, KeyCode::F(12));
        assert_eq!(binding("f12").modifiers, KeyModifiers::NONE);
        assert_eq!(binding("ctrl-`").code, KeyCode::Char('`'));
        assert_eq!(binding("ctrl-\\").code, KeyCode::Char('\\'));
    }

    #[test]
    fn a_binding_that_is_not_a_key_is_an_error() {
        for bad in [
            "",
            "ctrl-",
            "ctrl",
            "ctrl-tt",
            "meta-t",
            "f13",
            "f0",
            "t",
            "ctrl-alt-",
        ] {
            assert!(Binding::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_binding_matches_its_key_and_nothing_else() {
        let b = binding("ctrl-t");
        assert!(b.matches(&press(KeyCode::Char('t'), KeyModifiers::CONTROL)));
        assert!(b.matches(&press(KeyCode::Char('T'), KeyModifiers::CONTROL)));
        assert!(!b.matches(&press(KeyCode::Char('t'), KeyModifiers::NONE)));
        assert!(!b.matches(&press(KeyCode::Char('t'), KeyModifiers::ALT)));
        assert!(!b.matches(&press(KeyCode::Char('y'), KeyModifiers::CONTROL)));
        assert!(binding("f12").matches(&press(KeyCode::F(12), KeyModifiers::NONE)));
    }
}
