//! Colour themes. `default` uses the terminal's own 16 colours. The others set
//! foreground colours in 24-bit RGB and leave the terminal background alone.

use ratatui::style::Color;

/// The colours the UI draws with, by role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub text: Color,
    pub dim: Color,
    pub border: Color,
    pub accent: Color,
    pub user: Color,
    pub ok: Color,
    pub err: Color,
    pub warn: Color,
    /// The `Important` callout.
    pub special: Color,
    /// Inline code.
    pub code: Color,
    pub link: Color,
    /// Background of added and removed diff lines. `Color::Reset` for none.
    pub add_bg: Color,
    pub del_bg: Color,
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub number: Color,
    pub ty: Color,
    pub func: Color,
}

/// Theme names, in the order `/theme` lists them.
pub const NAMES: &[&str] = &[
    "default",
    "catppuccin-latte",
    "catppuccin-frappe",
    "catppuccin-macchiato",
    "catppuccin-mocha",
    "tokyo-night",
];

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::Rgb(r, g, b)
}

/// The base colours of one palette.
struct Palette {
    text: u32,
    dim: u32,
    border: u32,
    blue: u32,
    lavender: u32,
    green: u32,
    red: u32,
    yellow: u32,
    orange: u32,
    purple: u32,
    add_bg: u32,
    del_bg: u32,
}

const fn build(name: &'static str, p: &Palette) -> Theme {
    Theme {
        name,
        text: rgb(p.text),
        dim: rgb(p.dim),
        border: rgb(p.border),
        accent: rgb(p.lavender),
        user: rgb(p.blue),
        ok: rgb(p.green),
        err: rgb(p.red),
        warn: rgb(p.yellow),
        special: rgb(p.purple),
        code: rgb(p.orange),
        link: rgb(p.blue),
        add_bg: rgb(p.add_bg),
        del_bg: rgb(p.del_bg),
        keyword: rgb(p.purple),
        string: rgb(p.green),
        comment: rgb(p.dim),
        number: rgb(p.orange),
        ty: rgb(p.yellow),
        func: rgb(p.blue),
    }
}

const DEFAULT: Theme = Theme {
    name: "default",
    text: Color::Reset,
    dim: Color::DarkGray,
    border: Color::DarkGray,
    accent: Color::Cyan,
    user: Color::Cyan,
    ok: Color::Green,
    err: Color::Red,
    warn: Color::Yellow,
    special: Color::Magenta,
    code: Color::Yellow,
    link: Color::Blue,
    add_bg: Color::Reset,
    del_bg: Color::Reset,
    keyword: Color::Magenta,
    string: Color::Green,
    comment: Color::DarkGray,
    number: Color::Yellow,
    ty: Color::Cyan,
    func: Color::Blue,
};

const LATTE: Palette = Palette {
    text: 0x4c4f69,
    dim: 0x8c8fa1,
    border: 0xbcc0cc,
    blue: 0x1e66f5,
    lavender: 0x7287fd,
    green: 0x40a02b,
    red: 0xd20f39,
    yellow: 0xdf8e1d,
    orange: 0xfe640b,
    purple: 0x8839ef,
    add_bg: 0xdcefd6,
    del_bg: 0xf6d9de,
};

const FRAPPE: Palette = Palette {
    text: 0xc6d0f5,
    dim: 0x838ba7,
    border: 0x51576d,
    blue: 0x8caaee,
    lavender: 0xbabbf1,
    green: 0xa6d189,
    red: 0xe78284,
    yellow: 0xe5c890,
    orange: 0xef9f76,
    purple: 0xca9ee6,
    add_bg: 0x3a4a40,
    del_bg: 0x53393f,
};

const MACCHIATO: Palette = Palette {
    text: 0xcad3f5,
    dim: 0x8087a2,
    border: 0x494d64,
    blue: 0x8aadf4,
    lavender: 0xb7bdf8,
    green: 0xa6da95,
    red: 0xed8796,
    yellow: 0xeed49f,
    orange: 0xf5a97f,
    purple: 0xc6a0f6,
    add_bg: 0x2f4136,
    del_bg: 0x4b2f38,
};

const MOCHA: Palette = Palette {
    text: 0xcdd6f4,
    dim: 0x7f849c,
    border: 0x45475a,
    blue: 0x89b4fa,
    lavender: 0xb4befe,
    green: 0xa6e3a1,
    red: 0xf38ba8,
    yellow: 0xf9e2af,
    orange: 0xfab387,
    purple: 0xcba6f7,
    add_bg: 0x26392c,
    del_bg: 0x452732,
};

const TOKYO_NIGHT: Palette = Palette {
    text: 0xc0caf5,
    dim: 0x737aa2,
    border: 0x3b4261,
    blue: 0x7aa2f7,
    lavender: 0x7dcfff,
    green: 0x9ece6a,
    red: 0xf7768e,
    yellow: 0xe0af68,
    orange: 0xff9e64,
    purple: 0xbb9af7,
    add_bg: 0x20303b,
    del_bg: 0x37222c,
};

impl Theme {
    /// The theme called `name`, if there is one.
    pub fn by_name(name: &str) -> Option<Self> {
        Some(match name {
            "default" => DEFAULT,
            "catppuccin-latte" => build("catppuccin-latte", &LATTE),
            "catppuccin-frappe" => build("catppuccin-frappe", &FRAPPE),
            "catppuccin-macchiato" => build("catppuccin-macchiato", &MACCHIATO),
            "catppuccin-mocha" => build("catppuccin-mocha", &MOCHA),
            "tokyo-night" => build("tokyo-night", &TOKYO_NIGHT),
            _ => return None,
        })
    }
}

impl Default for Theme {
    fn default() -> Self {
        DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_name_resolves_to_itself() {
        for name in NAMES {
            assert_eq!(Theme::by_name(name).map(|t| t.name), Some(*name));
        }
        assert!(Theme::by_name("nope").is_none());
    }
}
