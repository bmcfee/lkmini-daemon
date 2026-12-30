/// Approximate RGB table for the Novation Launchkey Mini MK3 128-entry velocity LED palette.
///
/// Index `0` is Off (black). Entries `1..=127` follow the standard Novation MK3 programmer
/// palette (neutrals, primary hues with brightness variants, and extended synth/mixer hues).
pub const PALETTE_RGB: [(u8, u8, u8); 128] = [
    // 0..=7: Off, greys, white, reds
    (0, 0, 0),       // 0  Off
    (97, 97, 97),    // 1  Dim grey
    (179, 179, 179), // 2  Light grey
    (255, 255, 255), // 3  White
    (255, 118, 118), // 4  Soft red
    (255, 32, 32),   // 5  Red
    (168, 20, 20),   // 6  Medium red
    (96, 12, 12),    // 7  Dim red
    // 8..=15: Oranges & yellows
    (255, 189, 108), // 8  Soft orange
    (255, 112, 0),   // 9  Orange
    (168, 72, 0),    // 10 Medium orange
    (96, 42, 0),     // 11 Dim orange
    (255, 255, 110), // 12 Soft yellow
    (255, 224, 0),   // 13 Yellow / Amber
    (168, 148, 0),   // 14 Medium yellow
    (96, 84, 0),     // 15 Dim yellow
    // 16..=23: Limes & greens
    (184, 255, 96),  // 16 Soft lime
    (132, 255, 0),   // 17 Lime
    (88, 168, 0),    // 18 Medium lime
    (52, 96, 0),     // 19 Dim lime
    (112, 255, 112), // 20 Soft green
    (0, 255, 32),    // 21 Green
    (0, 168, 20),    // 22 Medium green
    (0, 96, 12),     // 23 Dim green
    // 24..=31: Spring greens & mints
    (112, 255, 168), // 24 Soft spring
    (0, 255, 112),   // 25 Spring green
    (0, 168, 72),    // 26 Medium spring
    (0, 96, 42),     // 27 Dim spring
    (112, 255, 212), // 28 Soft mint
    (0, 255, 176),   // 29 Mint
    (0, 168, 116),   // 30 Medium mint
    (0, 96, 68),     // 31 Dim mint
    // 32..=39: Teals & cyans
    (112, 240, 255), // 32 Soft teal
    (0, 224, 232),   // 33 Teal
    (0, 148, 156),   // 34 Medium teal
    (0, 84, 92),     // 35 Dim teal
    (118, 212, 255), // 36 Soft cyan
    (0, 196, 255),   // 37 Cyan
    (0, 128, 168),   // 38 Medium cyan
    (0, 74, 96),     // 39 Dim cyan
    // 40..=47: Sky & pure blues
    (118, 164, 255), // 40 Soft sky
    (0, 124, 255),   // 41 Sky
    (0, 82, 168),    // 42 Medium sky
    (0, 48, 96),     // 43 Dim sky
    (118, 118, 255), // 44 Soft blue
    (24, 56, 255),   // 45 Blue
    (16, 36, 168),   // 46 Medium blue
    (10, 22, 96),    // 47 Dim blue
    // 48..=55: Purples & violets/magentas
    (168, 118, 255), // 48 Soft purple
    (124, 32, 255),  // 49 Purple
    (82, 20, 168),   // 50 Medium purple
    (48, 12, 96),    // 51 Dim purple
    (255, 118, 255), // 52 Soft magenta
    (224, 0, 255),   // 53 Violet / Magenta
    (148, 0, 168),   // 54 Medium magenta
    (84, 0, 96),     // 55 Dim magenta
    // 56..=63: Pinks & warm accents
    (255, 118, 184), // 56 Soft pink
    (255, 0, 132),   // 57 Pink
    (168, 0, 88),    // 58 Medium pink
    (96, 0, 52),     // 59 Dim pink
    (255, 56, 0),    // 60 Vermilion
    (184, 92, 0),    // 61 Rust amber
    (148, 124, 0),   // 62 Olive gold
    (68, 124, 0),    // 63 Moss green
    // 64..=79: Extended Novation MK3 palette
    (0, 96, 20),     // 64 Forest green
    (0, 108, 92),    // 65 Deep teal
    (0, 96, 168),    // 66 Ocean blue
    (0, 24, 255),    // 67 Cobalt
    (0, 82, 108),    // 68 Slate cyan
    (68, 0, 224),    // 69 Indigo
    (148, 148, 148), // 70 Neutral grey
    (64, 64, 64),    // 71 Dark charcoal
    (255, 0, 0),     // 72 Pure red
    (204, 255, 64),  // 73 Chartreuse
    (176, 232, 0),   // 74 Yellow-green
    (96, 255, 0),    // 75 Bright lime
    (0, 176, 0),     // 76 Kelly green
    (0, 255, 148),   // 77 Seafoam
    (0, 184, 255),   // 78 Cerulean
    (0, 64, 255),    // 79 Royal blue
    // 80..=95
    (92, 0, 255),    // 80 Deep violet
    (168, 0, 255),   // 81 Electric purple
    (196, 32, 148),  // 82 Orchid
    (96, 40, 16),    // 83 Warm brown
    (255, 84, 0),    // 84 Tangerine
    (148, 232, 24),  // 85 Apple green
    (112, 255, 48),  // 86 Neon green
    (0, 255, 0),     // 87 Pure green
    (64, 255, 64),   // 88 Pastel green
    (96, 255, 132),  // 89 Light mint
    (64, 255, 224),  // 90 Aqua
    (104, 168, 255), // 91 Periwinkle
    (72, 104, 224),  // 92 Cornflower
    (148, 124, 240), // 93 Lavender
    (224, 48, 255),  // 94 Hot lilac
    (255, 0, 96),    // 95 Crimson pink
    // 96..=111
    (255, 148, 0),  // 96 Marigold
    (212, 196, 0),  // 97 Mustard
    (164, 255, 0),  // 98 Acid lime
    (148, 112, 20), // 99 Ochre
    (92, 72, 12),   // 100 Dark ochre
    (24, 104, 32),  // 101 Pine
    (32, 112, 68),  // 102 Jade
    (36, 40, 68),   // 103 Midnight
    (32, 56, 124),  // 104 Navy
    (132, 84, 40),  // 105 Copper
    (196, 16, 16),  // 106 Brick red
    (232, 96, 84),  // 107 Coral
    (232, 128, 48), // 108 Apricot
    (255, 232, 64), // 109 Canary
    (168, 232, 72), // 110 Pistachio
    (124, 204, 28), // 111 Leaf green
    // 112..=127
    (52, 52, 84),    // 112 Dusk
    (224, 255, 132), // 113 Pale lime
    (148, 255, 204), // 114 Ice mint
    (176, 176, 255), // 115 Ice blue
    (168, 124, 255), // 116 Iris
    (92, 92, 92),    // 117 Mid grey
    (136, 136, 136), // 118 Silver
    (224, 255, 255), // 119 Ice white
    (184, 0, 0),     // 120 Dark red
    (84, 0, 0),      // 121 Deep maroon
    (32, 212, 0),    // 122 Vivid green
    (16, 92, 0),     // 123 Deep green
    (204, 168, 0),   // 124 Gold
    (92, 72, 0),     // 125 Dark gold
    (212, 112, 0),   // 126 Deep orange
    (108, 36, 0),    // 127 Burnt orange
];

/// Look up the approximate RGB triple for a Launchkey palette index (`0..=127`).
#[inline]
pub const fn palette_rgb(index: u8) -> (u8, u8, u8) {
    PALETTE_RGB[(index & 0x7F) as usize]
}

/// Find the closest Launchkey palette index (`0..=127`) for an arbitrary 24-bit RGB color.
pub fn nearest_palette_index(r: u8, g: u8, b: u8) -> u8 {
    if r == 0 && g == 0 && b == 0 {
        return 0;
    }
    let mut best_idx = 1u8;
    let mut best_dist = i32::MAX;
    for (idx, &(pr, pg, pb)) in PALETTE_RGB.iter().enumerate().skip(1) {
        let dr = i32::from(r) - i32::from(pr);
        let dg = i32::from(g) - i32::from(pg);
        let db = i32::from(b) - i32::from(pb);
        let dist = dr * dr + dg * dg + db * db;
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx as u8;
            if dist == 0 {
                break;
            }
        }
    }
    best_idx
}

/// Parse a `#RRGGBB` or `RRGGBB` hex color string into `(r, g, b)`.
pub fn parse_hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Format an `(r, g, b)` triple as `#RRGGBB`.
pub fn format_hex_rgb(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Compute WCAG relative luminance in `[0.0, 1.0]` for an sRGB color.
pub fn relative_luminance(rgb: (u8, u8, u8)) -> f32 {
    fn channel(v: u8) -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb.0) + 0.7152 * channel(rgb.1) + 0.0722 * channel(rgb.2)
}

/// Return a high-contrast foreground text RGB color (near-black or near-white) for `bg`.
pub fn contrasting_text_rgb(bg: (u8, u8, u8)) -> (u8, u8, u8) {
    if relative_luminance(bg) > 0.34 {
        (16, 18, 22)
    } else {
        (244, 246, 250)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_has_128_entries_and_off_is_black() {
        assert_eq!(PALETTE_RGB.len(), 128);
        assert_eq!(PALETTE_RGB[0], (0, 0, 0));
        assert_eq!(PALETTE_RGB[3], (255, 255, 255));
        // Masking prevents out-of-bounds panic for indices >= 128
        assert_eq!(palette_rgb(128), PALETTE_RGB[0]);
        assert_eq!(palette_rgb(255), PALETTE_RGB[127]);
    }

    #[test]
    fn contrasting_text_picks_dark_on_white_and_light_on_black() {
        assert_eq!(contrasting_text_rgb((0, 0, 0)), (244, 246, 250));
        assert_eq!(contrasting_text_rgb((255, 255, 255)), (16, 18, 22));
        assert_eq!(contrasting_text_rgb(palette_rgb(13)), (16, 18, 22)); // bright yellow
        assert_eq!(contrasting_text_rgb(palette_rgb(47)), (244, 246, 250)); // dim blue
    }

    #[test]
    fn nearest_palette_and_hex_rgb_helpers() {
        assert_eq!(nearest_palette_index(0, 0, 0), 0);
        assert_eq!(nearest_palette_index(255, 255, 255), 3);
        assert_eq!(nearest_palette_index(255, 0, 0), 72);
        assert_eq!(nearest_palette_index(0, 255, 0), 87);
        assert_eq!(nearest_palette_index(0, 0, 255), 67); // exact (0,24,255) = 67

        assert_eq!(parse_hex_rgb("#FF8040"), Some((255, 128, 64)));
        assert_eq!(parse_hex_rgb("00ff10"), Some((0, 255, 16)));
        assert_eq!(parse_hex_rgb("#12345"), None);
        assert_eq!(parse_hex_rgb("#GGGGGG"), None);
        assert_eq!(format_hex_rgb(0x1A, 0x2B, 0x03), "#1A2B03");
    }
}
