//! Pirate pixel art: shared palette, cell renderer, and pixel maps.
//! '.' is transparent. Verbatim data; rendering only.

use gpui::{Div, ParentElement, Rgba, Styled, div, px, rgb};

fn char_color(c: char) -> Option<Rgba> {
    Some(match c {
        '.' => return None,
        'K' => rgb(0xe9e2ce), // bone
        'R' => rgb(0xb03a2e), // bandana red
        'E' => rgb(0x14181d), // near-black
        'S' => rgb(0xc7d2d9), // steel light
        's' => rgb(0x7e8f9b), // steel dark
        'G' => rgb(0xe3b341), // gold
        'g' => rgb(0xffd76a), // gold light
        'B' => rgb(0x8a5a33), // wood
        'b' => rgb(0x5b3a20), // wood dark
        'P' => rgb(0xe8d5a8), // parchment
        'T' => rgb(0x27a383), // parrot teal
        't' => rgb(0x5cc7a6), // parrot light
        'd' => rgb(0x176b57), // parrot wing dark
        'Y' => rgb(0xe8b73a), // beak
        _ => return None,
    })
}

/// Render a pixel-art map as nested flex rows of `px`-sized cells.
pub fn pixel_art(rows: &[&str], cell_px: f32) -> Div {
    let mut col = div().flex().flex_col();
    for row in rows {
        let mut line = div().flex();
        for c in row.chars() {
            let cell = div().w(px(cell_px)).h(px(cell_px));
            line = line.child(match char_color(c) {
                Some(color) => cell.bg(color),
                None => cell,
            });
        }
        col = col.child(line);
    }
    col
}

pub const SKULL: &[&str] = &[
    "..RRRRRRR..",
    ".RRRRRRRRR.",
    "KKKKKKKKKKK",
    "KKEEKKEEKKK",
    "KKEEKKEEKKK",
    "KKKKEEKKKKK",
    ".KKKKKKKKK.",
    ".K.K.K.K.K.",
    "..KKKKKKK..",
];

pub const SWORDS: &[&str] = &[
    "S.......S",
    ".S.....S.",
    "..S...S..",
    "...S.S...",
    "....S....",
    "...S.S...",
    "..S...S..",
    ".S.....S.",
    "S.......S",
];

pub const SHIP: &[&str] = &[
    ".......R......",
    ".......S......",
    ".......SPP....",
    ".......SPPP...",
    ".......SPPPP..",
    ".......SPPPPP.",
    "..BBBBBBBBBBBB",
    ".BBBBBBBBBBBB.",
    "..bbbbbbbbbb..",
];

pub const CHEST_LID: &[&str] = &[".BBBBBBBBBB.", "BbbbbbbbbbbB", "BsBBBBBBBBsB"];

pub const CHEST_COINS: &[&str] = &[".GgGgGGgGg..", "GgGgGgGgGgGg"];

pub const CHEST_BASE: &[&str] = &[
    "BBBBBGGGBBBB",
    "BBBBBGEGBBBB",
    "bbbbbbbbbbbb",
    "bBBBBBBBBBBb",
];

pub const PARROT_A: &[&str] = &[
    "..TTTT....",
    ".TTTTTTT..",
    ".TETTTYY..",
    ".TTTTYYY..",
    "..TTTT....",
    ".TTTTd....",
    ".TTddTT...",
    "..TTTTtt..",
    "..TT..TT..",
];

pub const PARROT_B: &[&str] = &[
    "..TTTT....",
    ".TTTTTTT..",
    ".TETTTYY..",
    ".TTTTYYY..",
    "..TTTT....",
    ".TTTdTT...",
    "TTTTdTT...",
    "..TTTTtt..",
    "..TT..TT..",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_maps_are_rectangular() {
        for (name, map) in [
            ("SKULL", SKULL),
            ("SWORDS", SWORDS),
            ("SHIP", SHIP),
            ("CHEST_LID", CHEST_LID),
            ("CHEST_COINS", CHEST_COINS),
            ("CHEST_BASE", CHEST_BASE),
            ("PARROT_A", PARROT_A),
            ("PARROT_B", PARROT_B),
        ] {
            let widths: Vec<usize> = map.iter().map(|r| r.chars().count()).collect();
            assert!(
                widths.windows(2).all(|w| w[0] == w[1]),
                "{name} rows differ in width: {widths:?}"
            );
        }
    }
}
