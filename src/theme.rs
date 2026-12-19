/// 24-bit color that does not depend on a GUI toolkit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Windows GDI `COLORREF` is `0x00BBGGRR`.
    pub const fn to_colorref(self) -> u32 {
        (self.b as u32) << 16 | (self.g as u32) << 8 | (self.r as u32)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub id: &'static str,
    pub label: &'static str,
    pub bg: Rgb,
    pub fg: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub panel: Rgb,
    pub accent: Rgb,
    pub ansi: [Rgb; 16],
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb::new(r, g, b)
}

pub const THEMES: &[Theme] = &[
    Theme {
        id: "crt-green",
        label: "Phosphor Green",
        bg: rgb(0x02, 0x0c, 0x04),
        fg: rgb(0x33, 0xff, 0x66),
        cursor: rgb(0x66, 0xff, 0x99),
        selection: rgb(0x0d, 0x3d, 0x1a),
        panel: rgb(0x04, 0x14, 0x08),
        accent: rgb(0x22, 0xcc, 0x55),
        ansi: [
            rgb(0x02, 0x0c, 0x04),
            rgb(0x1a, 0x88, 0x33),
            rgb(0x33, 0xff, 0x66),
            rgb(0x88, 0xff, 0x44),
            rgb(0x22, 0xaa, 0x55),
            rgb(0x44, 0xcc, 0x66),
            rgb(0x55, 0xee, 0x88),
            rgb(0xcc, 0xff, 0xcc),
            rgb(0x11, 0x33, 0x18),
            rgb(0x33, 0xbb, 0x55),
            rgb(0x66, 0xff, 0x88),
            rgb(0xaa, 0xff, 0x66),
            rgb(0x44, 0xdd, 0x77),
            rgb(0x77, 0xee, 0x99),
            rgb(0x99, 0xff, 0xbb),
            rgb(0xee, 0xff, 0xee),
        ],
    },
    Theme {
        id: "amber",
        label: "Phosphor Amber",
        bg: rgb(0x12, 0x0a, 0x00),
        fg: rgb(0xff, 0xb0, 0x00),
        cursor: rgb(0xff, 0xcc, 0x55),
        selection: rgb(0x4a, 0x2e, 0x00),
        panel: rgb(0x1a, 0x10, 0x00),
        accent: rgb(0xff, 0x99, 0x00),
        ansi: [
            rgb(0x12, 0x0a, 0x00),
            rgb(0xaa, 0x55, 0x00),
            rgb(0xff, 0xb0, 0x00),
            rgb(0xff, 0xd0, 0x55),
            rgb(0xcc, 0x77, 0x00),
            rgb(0xdd, 0x88, 0x22),
            rgb(0xff, 0xc0, 0x44),
            rgb(0xff, 0xe6, 0xb3),
            rgb(0x3a, 0x22, 0x00),
            rgb(0xcc, 0x66, 0x00),
            rgb(0xff, 0xc0, 0x33),
            rgb(0xff, 0xdd, 0x77),
            rgb(0xee, 0x99, 0x22),
            rgb(0xff, 0xaa, 0x44),
            rgb(0xff, 0xd0, 0x88),
            rgb(0xff, 0xf4, 0xdd),
        ],
    },
    Theme {
        id: "dark",
        label: "Modern Dark",
        bg: rgb(0x12, 0x14, 0x18),
        fg: rgb(0xd6, 0xdb, 0xe5),
        cursor: rgb(0x7a, 0xa2, 0xf7),
        selection: rgb(0x2a, 0x3a, 0x55),
        panel: rgb(0x1a, 0x1d, 0x24),
        accent: rgb(0x7a, 0xa2, 0xf7),
        ansi: [
            rgb(0x1a, 0x1d, 0x24),
            rgb(0xf7, 0x76, 0x8e),
            rgb(0x9e, 0xce, 0x6a),
            rgb(0xe0, 0xaf, 0x68),
            rgb(0x7a, 0xa2, 0xf7),
            rgb(0xbb, 0x9a, 0xf7),
            rgb(0x7d, 0xcf, 0xff),
            rgb(0xc0, 0xca, 0xf5),
            rgb(0x41, 0x48, 0x68),
            rgb(0xff, 0x7a, 0x93),
            rgb(0xb9, 0xf2, 0x7c),
            rgb(0xff, 0xc7, 0x77),
            rgb(0x7d, 0xa6, 0xff),
            rgb(0xc0, 0xa0, 0xff),
            rgb(0x0d, 0xb9, 0xd7),
            rgb(0xff, 0xff, 0xff),
        ],
    },
    Theme {
        id: "dracula",
        label: "Dracula",
        bg: rgb(0x28, 0x2a, 0x36),
        fg: rgb(0xf8, 0xf8, 0xf2),
        cursor: rgb(0xf8, 0xf8, 0xf2),
        selection: rgb(0x44, 0x47, 0x5a),
        panel: rgb(0x21, 0x22, 0x2c),
        accent: rgb(0xbd, 0x93, 0xf9),
        ansi: [
            rgb(0x21, 0x22, 0x2c),
            rgb(0xff, 0x55, 0x55),
            rgb(0x50, 0xfa, 0x7b),
            rgb(0xf1, 0xfa, 0x8c),
            rgb(0xbd, 0x93, 0xf9),
            rgb(0xff, 0x79, 0xc6),
            rgb(0x8b, 0xe9, 0xfd),
            rgb(0xf8, 0xf8, 0xf2),
            rgb(0x62, 0x72, 0xa4),
            rgb(0xff, 0x6e, 0x6e),
            rgb(0x69, 0xff, 0x94),
            rgb(0xff, 0xff, 0xa5),
            rgb(0xd6, 0xac, 0xff),
            rgb(0xff, 0x92, 0xdf),
            rgb(0xa4, 0xff, 0xff),
            rgb(0xff, 0xff, 0xff),
        ],
    },
    Theme {
        id: "light",
        label: "Clean Light",
        bg: rgb(0xf7, 0xf7, 0xf5),
        fg: rgb(0x1f, 0x23, 0x28),
        cursor: rgb(0x09, 0x69, 0xda),
        selection: rgb(0xc8, 0xdd, 0xf8),
        panel: rgb(0xee, 0xee, 0xea),
        accent: rgb(0x09, 0x69, 0xda),
        ansi: [
            rgb(0x1f, 0x23, 0x28),
            rgb(0xcf, 0x22, 0x2e),
            rgb(0x1a, 0x7f, 0x37),
            rgb(0x9a, 0x67, 0x00),
            rgb(0x09, 0x69, 0xda),
            rgb(0x82, 0x50, 0xdf),
            rgb(0x1b, 0x7c, 0x83),
            rgb(0x6e, 0x77, 0x81),
            rgb(0x57, 0x60, 0x6a),
            rgb(0xa4, 0x0e, 0x26),
            rgb(0x2d, 0xa4, 0x4e),
            rgb(0xbf, 0x87, 0x00),
            rgb(0x21, 0x8b, 0xff),
            rgb(0xa4, 0x75, 0xf9),
            rgb(0x31, 0x92, 0xaa),
            rgb(0x8c, 0x95, 0x9f),
        ],
    },
];

pub fn theme_by_id(id: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(&THEMES[2])
}

/// Surfaces used by modal dialogs. Dark themes keep fields lighter than the
/// dialog so text stays readable without pitch-black boxes on a white sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogColors {
    pub bg: Rgb,
    pub label: Rgb,
    pub field: Rgb,
    pub field_text: Rgb,
    pub button: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
    pub dark: bool,
}

pub fn dialog_colors(theme: &Theme) -> DialogColors {
    if theme.id == "light" {
        return DialogColors {
            bg: Rgb::new(0xf3, 0xf4, 0xf6),
            label: Rgb::new(0x1f, 0x23, 0x28),
            field: Rgb::new(0xff, 0xff, 0xff),
            field_text: Rgb::new(0x1f, 0x23, 0x28),
            button: Rgb::new(0xe6, 0xe8, 0xec),
            border: Rgb::new(0xc5, 0xc9, 0xd1),
            accent: theme.accent,
            dark: false,
        };
    }
    if theme.id == "dark" {
        return DialogColors {
            bg: Rgb::new(0x1e, 0x1f, 0x26),
            label: Rgb::new(0xd8, 0xdc, 0xe6),
            field: Rgb::new(0x2a, 0x2c, 0x36),
            field_text: Rgb::new(0xe8, 0xec, 0xf4),
            button: Rgb::new(0x2d, 0x30, 0x3c),
            border: Rgb::new(0x3d, 0x41, 0x50),
            accent: theme.accent,
            dark: true,
        };
    }
    let bg = lift(theme.panel, theme.fg, 16);
    DialogColors {
        bg,
        label: theme.fg,
        field: lift(bg, theme.fg, 22),
        field_text: theme.fg,
        button: lift(bg, theme.fg, 28),
        border: lift(bg, theme.fg, 48),
        accent: theme.accent,
        dark: true,
    }
}

fn lift(base: Rgb, toward: Rgb, amount: u16) -> Rgb {
    let mix =
        |a: u8, b: u8| -> u8 { ((a as u16 * (255 - amount) + b as u16 * amount) / 255) as u8 };
    Rgb::new(
        mix(base.r, toward.r),
        mix(base.g, toward.g),
        mix(base.b, toward.b),
    )
}

/// Checkbox controls are a compact box. The row label is a separate static.
pub const DIALOG_CHECKBOX_PX: i32 = 22;

pub fn xterm_256(idx: u8) -> Rgb {
    if idx < 16 {
        // caller should use theme ansi; provide a fallback cube
        const BASE: [(u8, u8, u8); 16] = [
            (0, 0, 0),
            (205, 0, 0),
            (0, 205, 0),
            (205, 205, 0),
            (0, 0, 238),
            (205, 0, 205),
            (0, 205, 205),
            (229, 229, 229),
            (127, 127, 127),
            (255, 0, 0),
            (0, 255, 0),
            (255, 255, 0),
            (92, 92, 255),
            (255, 0, 255),
            (0, 255, 255),
            (255, 255, 255),
        ];
        let (r, g, b) = BASE[idx as usize];
        return Rgb::new(r, g, b);
    }
    if idx < 232 {
        let i = idx - 16;
        let r = i / 36;
        let g = (i % 36) / 6;
        let b = i % 6;
        let conv = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        return Rgb::new(conv(r), conv(g), conv(b));
    }
    let v = 8 + (idx - 232) * 10;
    Rgb::new(v, v, v)
}

pub fn cell_color(color: vt100::Color, theme: &Theme, foreground: bool) -> Rgb {
    match color {
        vt100::Color::Default => {
            if foreground {
                theme.fg
            } else {
                theme.bg
            }
        }
        vt100::Color::Idx(i) => {
            if i < 16 {
                theme.ansi[i as usize]
            } else {
                xterm_256(i)
            }
        }
        vt100::Color::Rgb(r, g, b) => Rgb::new(r, g, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_builtin_themes() {
        let ids: Vec<_> = THEMES.iter().map(|t| t.id).collect();
        assert_eq!(ids, ["crt-green", "amber", "dark", "dracula", "light"]);
        assert_ne!(xterm_256(196), xterm_256(232));
        assert_eq!(Rgb::new(1, 2, 3).to_colorref(), 0x00030201);
    }

    #[test]
    fn dark_dialog_fields_are_lifted_not_pitch_black() {
        let colors = dialog_colors(theme_by_id("dark"));
        assert!(colors.dark);
        assert_eq!(colors.bg, Rgb::new(0x1e, 0x1f, 0x26));
        assert_eq!(colors.field, Rgb::new(0x2a, 0x2c, 0x36));
        assert_eq!(colors.field_text, Rgb::new(0xe8, 0xec, 0xf4));
        assert_ne!(colors.field, Rgb::new(0x0d, 0x0d, 0x10));
        assert!(luma(colors.field) > luma(colors.bg));
        assert!(luma(colors.bg) < 80);
    }

    #[test]
    fn light_dialog_stays_light_and_checkbox_is_compact() {
        let colors = dialog_colors(theme_by_id("light"));
        assert!(!colors.dark);
        assert!(luma(colors.bg) > 200);
        assert!(luma(colors.field) > 200);
        assert!(luma(colors.label) < 80);
        assert_eq!(DIALOG_CHECKBOX_PX, 22);
        let green = dialog_colors(theme_by_id("crt-green"));
        assert!(green.dark);
        assert!(luma(green.field) > luma(green.bg));
    }

    fn luma(c: Rgb) -> u16 {
        (c.r as u16 * 3 + c.g as u16 * 6 + c.b as u16) / 10
    }
}
