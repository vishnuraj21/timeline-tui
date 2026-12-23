//! Warm charcoal and cream with a few earthy accents. The accents color text and marks; behind
//! them are only faint tints of the same hues, all about equally dark.

use std::sync::LazyLock;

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

macro_rules! palette {
    ($($name:ident = $hex:literal;)*) => {
        $(pub static $name: LazyLock<Color> = LazyLock::new(|| color($hex));)*
    };
}

palette! {
    BACKGROUND = 0x1c1a18;
    PANEL = 0x242120;
    LINE = 0x3d3733;
    RULE_LINE = 0x2f2a27;
    TEXT = 0xd9d0c1;
    MUTED = 0x928879;
    ACCENT = 0x8dbbaa;
    TODAY = 0x322e2a;
    THIS_WEEK = 0x22201d;
    WEEKEND = 0x262321;
    CURSOR = 0x5c4f28;
    EDITING = 0x121110;
    VACATION = 0xadb97d;
    VACATION_TINT = 0x2b2c20;
    ON_CALL = 0xdba866;
    ON_CALL_TINT = 0x352a1d;
    DEADLINE = 0xdf857c;
    DEADLINE_TINT = 0x402826;
    DEADLINE_ROW = 0x2b211f;
    BLOCKED = 0xc09fbd;
    ERROR = 0xdf857c;
}
