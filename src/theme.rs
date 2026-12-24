//! The dark theme is warm charcoal and cream with a few earthy accents. The accents color text
//! and marks; behind them are only faint tints of the same hues, all about equally dark.
//!
//! The light theme has the web app's colors, with its green and orange darkened to be readable
//! as text.

use std::{cell::Cell, ops::Deref, sync::LazyLock};

use ratatui::style::Color;

/// Older terminals show 24-bit colors wrongly, so those get the nearest of 256.
/// Every Windows 10 and 11 terminal shows them, but does not say so.
static TRUE_COLOR: LazyLock<bool> = LazyLock::new(|| {
    cfg!(windows)
        || std::env::var("COLORTERM").is_ok_and(|value| value == "truecolor" || value == "24bit")
});

fn color(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    if *TRUE_COLOR {
        return Color::Rgb(r, g, b);
    }
    let distance = |x: [u8; 3]| -> i32 {
        [r, g, b].iter().zip(x).map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2)).sum()
    };
    let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
    let cube = (0..216u8).map(|i| (16 + i, [level(i / 36), level(i / 6 % 6), level(i % 6)]));
    let grays = (0..24u8).map(|i| (232 + i, [8 + 10 * i; 3]));
    let nearest = cube.chain(grays).min_by_key(|(_, rgb)| distance(*rgb));
    Color::Indexed(nearest.map_or(7, |(index, _)| index))
}

thread_local! {
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Picks the theme for everything drawn after this.
pub fn set_light(light: bool) {
    LIGHT.set(light);
}

/// A color of the current theme, read as `*NAME`.
pub struct Shade {
    dark: LazyLock<Color>,
    light: LazyLock<Color>,
}

impl Deref for Shade {
    type Target = Color;

    fn deref(&self) -> &Color {
        if LIGHT.get() { &self.light } else { &self.dark }
    }
}

macro_rules! palette {
    ($($name:ident = $dark:literal, $light:literal;)*) => {
        $(pub static $name: Shade = Shade {
            dark: LazyLock::new(|| color($dark)),
            light: LazyLock::new(|| color($light)),
        };)*
    };
}

// Dark, then light.
palette! {
    BACKGROUND = 0x1c1a18, 0xffffff;
    PANEL = 0x242120, 0xf6f7f9;
    LINE = 0x3d3733, 0xe1e4ea;
    RULE_LINE = 0x2f2a27, 0xe1e4ea;
    TEXT = 0xd9d0c1, 0x2a303c;
    MUTED = 0x928879, 0x626a79;
    ACCENT = 0x8dbbaa, 0x4a5f8a;
    TODAY = 0x322e2a, 0xe4eaf5;
    THIS_WEEK = 0x22201d, 0xf5f7fb;
    WEEKEND = 0x262321, 0xf1f2f5;
    CURSOR = 0x5c4f28, 0xf7edcb;
    EDITING = 0x121110, 0xf7edcb;
    VACATION = 0xadb97d, 0x3a6249;
    SUN = 0xecc94b, 0xe0a100;
    VACATION_TINT = 0x2b2c20, 0xd0e1d5;
    ON_CALL = 0xdba866, 0x85501f;
    ON_CALL_TINT = 0x352a1d, 0xf1d6bc;
    DEADLINE = 0xdf857c, 0xb0493f;
    DEADLINE_TEXT = 0xdf857c, 0xffffff;
    DEADLINE_TINT = 0x402826, 0xb0493f;
    DEADLINE_ROW = 0x2b211f, 0xf8edeb;
    DONE = 0x9fc67c, 0x247a43;
    PLANNED = 0xdba866, 0x4a5f8a;
    BLOCKED = 0xc09fbd, 0x566075;
    ERROR = 0xdf857c, 0xb0493f;
}
