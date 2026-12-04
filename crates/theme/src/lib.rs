use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    HighContrast,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::HighContrast,
            Self::HighContrast => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::HighContrast => "High Contrast",
        }
    }

    pub fn palette(self) -> LeThemePalette {
        match self {
            Self::Dark => LeThemePalette::dark(),
            Self::Light => LeThemePalette::light(),
            Self::HighContrast => LeThemePalette::high_contrast(),
        }
    }
}

/// 8-bit sRGB + Alpha color token matching CSS tokens in `/src/index.css` 1:1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Packs as `0xRRGGBBAA` for `gpui_kit::rgba(...)`.
    pub const fn to_rgba_u32(self) -> u32 {
        ((self.r as u32) << 24) | ((self.g as u32) << 16) | ((self.b as u32) << 8) | (self.a as u32)
    }

    /// Packs as `0xRRGGBB` for `gpui_kit::rgb(...)`.
    pub const fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxPalette {
    pub keyword: RgbaColor,
    pub ty: RgbaColor,
    pub function: RgbaColor,
    pub string: RgbaColor,
    pub number: RgbaColor,
    pub comment: RgbaColor,
    pub macro_call: RgbaColor,
    pub operator: RgbaColor,
    pub property: RgbaColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeThemePalette {
    pub mode: ThemeMode,
    pub bg_canvas: RgbaColor,
    pub bg_surface: RgbaColor,
    pub bg_elevated: RgbaColor,
    pub bg_hover: RgbaColor,
    pub bg_active: RgbaColor,
    pub bg_editor: RgbaColor,
    pub bg_gutter: RgbaColor,
    pub bg_line_active: RgbaColor,
    pub bg_selection: RgbaColor,
    pub border: RgbaColor,
    pub border_strong: RgbaColor,
    pub text_primary: RgbaColor,
    pub text_secondary: RgbaColor,
    pub text_muted: RgbaColor,
    pub accent: RgbaColor,
    pub accent_hover: RgbaColor,
    pub accent_soft: RgbaColor,
    pub accent_fg: RgbaColor,
    pub success: RgbaColor,
    pub warning: RgbaColor,
    pub danger: RgbaColor,
    pub diff_add_bg: RgbaColor,
    pub diff_del_bg: RgbaColor,
    pub mark_amber: RgbaColor,
    pub mark_sky: RgbaColor,
    pub mark_emerald: RgbaColor,
    pub mark_rose: RgbaColor,
    pub bookmark_bg: RgbaColor,
    pub syntax: SyntaxPalette,
}

impl LeThemePalette {
    /// 1:1 match with `[data-theme="light"]` in `src/index.css`.
    pub const fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            bg_canvas: RgbaColor::rgb(0xee, 0xf1, 0xf5),
            bg_surface: RgbaColor::rgb(0xf4, 0xf6, 0xf9),
            bg_elevated: RgbaColor::rgb(0xea, 0xed, 0xf2),
            bg_hover: RgbaColor::rgb(0xe8, 0xec, 0xf2),
            bg_active: RgbaColor::rgb(0xe2, 0xe8, 0xf0),
            bg_editor: RgbaColor::rgb(0xff, 0xff, 0xff),
            bg_gutter: RgbaColor::rgb(0xf8, 0xf9, 0xfb),
            bg_line_active: RgbaColor::rgba(37, 99, 235, 14),
            bg_selection: RgbaColor::rgba(37, 99, 235, 41),
            border: RgbaColor::rgb(0xe2, 0xe6, 0xed),
            border_strong: RgbaColor::rgb(0xcb, 0xd3, 0xdf),
            text_primary: RgbaColor::rgb(0x14, 0x18, 0x20),
            text_secondary: RgbaColor::rgb(0x4a, 0x55, 0x68),
            text_muted: RgbaColor::rgb(0x71, 0x80, 0x96),
            accent: RgbaColor::rgb(0x25, 0x63, 0xeb),
            accent_hover: RgbaColor::rgb(0x1d, 0x4e, 0xd8),
            accent_soft: RgbaColor::rgba(37, 99, 235, 26),
            accent_fg: RgbaColor::rgb(0xff, 0xff, 0xff),
            success: RgbaColor::rgb(0x15, 0x80, 0x3d),
            warning: RgbaColor::rgb(0xb4, 0x53, 0x09),
            danger: RgbaColor::rgb(0xb9, 0x1c, 0x1c),
            diff_add_bg: RgbaColor::rgba(22, 163, 74, 26),
            diff_del_bg: RgbaColor::rgba(220, 38, 38, 26),
            mark_amber: RgbaColor::rgba(245, 158, 11, 71),
            mark_sky: RgbaColor::rgba(14, 165, 233, 61),
            mark_emerald: RgbaColor::rgba(16, 185, 129, 61),
            mark_rose: RgbaColor::rgba(244, 63, 94, 61),
            bookmark_bg: RgbaColor::rgba(59, 130, 246, 20),
            syntax: SyntaxPalette {
                keyword: RgbaColor::rgb(0x93, 0x33, 0xea),
                ty: RgbaColor::rgb(0x03, 0x69, 0xa1),
                function: RgbaColor::rgb(0x1d, 0x4e, 0xd8),
                string: RgbaColor::rgb(0x15, 0x80, 0x3d),
                number: RgbaColor::rgb(0xb4, 0x53, 0x09),
                comment: RgbaColor::rgb(0x71, 0x80, 0x96),
                macro_call: RgbaColor::rgb(0x0f, 0x76, 0x6e),
                operator: RgbaColor::rgb(0x47, 0x55, 0x69),
                property: RgbaColor::rgb(0x0e, 0x74, 0x90),
            },
        }
    }

    /// 1:1 match with `[data-theme="dark"]` in `src/index.css`.
    pub const fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            bg_canvas: RgbaColor::rgb(0x13, 0x15, 0x1a),
            bg_surface: RgbaColor::rgb(0x18, 0x1b, 0x21),
            bg_elevated: RgbaColor::rgb(0x1f, 0x23, 0x2b),
            bg_hover: RgbaColor::rgb(0x26, 0x2b, 0x35),
            bg_active: RgbaColor::rgb(0x2d, 0x33, 0x3f),
            bg_editor: RgbaColor::rgb(0x15, 0x18, 0x1e),
            bg_gutter: RgbaColor::rgb(0x15, 0x18, 0x1e),
            bg_line_active: RgbaColor::rgba(148, 163, 184, 18),
            bg_selection: RgbaColor::rgba(59, 130, 246, 64),
            border: RgbaColor::rgb(0x25, 0x29, 0x32),
            border_strong: RgbaColor::rgb(0x35, 0x3b, 0x48),
            text_primary: RgbaColor::rgb(0xe6, 0xea, 0xf0),
            text_secondary: RgbaColor::rgb(0xa1, 0xab, 0xb9),
            text_muted: RgbaColor::rgb(0x6c, 0x76, 0x87),
            accent: RgbaColor::rgb(0x3b, 0x82, 0xf6),
            accent_hover: RgbaColor::rgb(0x60, 0xa5, 0xfa),
            accent_soft: RgbaColor::rgba(59, 130, 246, 36),
            accent_fg: RgbaColor::rgb(0xff, 0xff, 0xff),
            success: RgbaColor::rgb(0x4a, 0xde, 0x80),
            warning: RgbaColor::rgb(0xfb, 0xbf, 0x24),
            danger: RgbaColor::rgb(0xf8, 0x71, 0x71),
            diff_add_bg: RgbaColor::rgba(34, 197, 94, 36),
            diff_del_bg: RgbaColor::rgba(248, 113, 113, 36),
            mark_amber: RgbaColor::rgba(251, 191, 36, 66),
            mark_sky: RgbaColor::rgba(56, 189, 248, 64),
            mark_emerald: RgbaColor::rgba(74, 222, 128, 61),
            mark_rose: RgbaColor::rgba(251, 113, 133, 66),
            bookmark_bg: RgbaColor::rgba(59, 130, 246, 26),
            syntax: SyntaxPalette {
                keyword: RgbaColor::rgb(0xc7, 0x92, 0xea),
                ty: RgbaColor::rgb(0x7d, 0xd3, 0xfc),
                function: RgbaColor::rgb(0x82, 0xaa, 0xff),
                string: RgbaColor::rgb(0xa3, 0xe6, 0x35),
                number: RgbaColor::rgb(0xf7, 0x8c, 0x6c),
                comment: RgbaColor::rgb(0x63, 0x6d, 0x83),
                macro_call: RgbaColor::rgb(0x5e, 0xea, 0xd4),
                operator: RgbaColor::rgb(0x89, 0xdd, 0xff),
                property: RgbaColor::rgb(0x7f, 0xdb, 0xca),
            },
        }
    }

    /// 1:1 match with `[data-theme="high-contrast"]` in `src/index.css`.
    pub const fn high_contrast() -> Self {
        Self {
            mode: ThemeMode::HighContrast,
            bg_canvas: RgbaColor::rgb(0x00, 0x00, 0x00),
            bg_surface: RgbaColor::rgb(0x07, 0x08, 0x0a),
            bg_elevated: RgbaColor::rgb(0x10, 0x12, 0x16),
            bg_hover: RgbaColor::rgb(0x1b, 0x1f, 0x26),
            bg_active: RgbaColor::rgb(0x26, 0x2b, 0x34),
            bg_editor: RgbaColor::rgb(0x00, 0x00, 0x00),
            bg_gutter: RgbaColor::rgb(0x00, 0x00, 0x00),
            bg_line_active: RgbaColor::rgba(255, 255, 255, 26),
            bg_selection: RgbaColor::rgba(56, 189, 248, 89),
            border: RgbaColor::rgb(0x4a, 0x55, 0x68),
            border_strong: RgbaColor::rgb(0x94, 0xa3, 0xb8),
            text_primary: RgbaColor::rgb(0xff, 0xff, 0xff),
            text_secondary: RgbaColor::rgb(0xe2, 0xe8, 0xf0),
            text_muted: RgbaColor::rgb(0xcb, 0xd5, 0xe1),
            accent: RgbaColor::rgb(0x38, 0xbd, 0xf8),
            accent_hover: RgbaColor::rgb(0x7d, 0xd3, 0xfc),
            accent_soft: RgbaColor::rgba(56, 189, 248, 56),
            accent_fg: RgbaColor::rgb(0x00, 0x00, 0x00),
            success: RgbaColor::rgb(0x4a, 0xde, 0x80),
            warning: RgbaColor::rgb(0xfd, 0xe0, 0x47),
            danger: RgbaColor::rgb(0xfc, 0xa5, 0xa5),
            diff_add_bg: RgbaColor::rgba(74, 222, 128, 51),
            diff_del_bg: RgbaColor::rgba(248, 113, 113, 51),
            mark_amber: RgbaColor::rgba(253, 224, 71, 97),
            mark_sky: RgbaColor::rgba(56, 189, 248, 97),
            mark_emerald: RgbaColor::rgba(74, 222, 128, 89),
            mark_rose: RgbaColor::rgba(253, 164, 175, 97),
            bookmark_bg: RgbaColor::rgba(56, 189, 248, 46),
            syntax: SyntaxPalette {
                keyword: RgbaColor::rgb(0xf0, 0xab, 0xfc),
                ty: RgbaColor::rgb(0x38, 0xbd, 0xf8),
                function: RgbaColor::rgb(0x93, 0xc5, 0xfd),
                string: RgbaColor::rgb(0x86, 0xef, 0xac),
                number: RgbaColor::rgb(0xfd, 0xba, 0x74),
                comment: RgbaColor::rgb(0x94, 0xa3, 0xb8),
                macro_call: RgbaColor::rgb(0x5e, 0xea, 0xd4),
                operator: RgbaColor::rgb(0xf8, 0xfa, 0xfc),
                property: RgbaColor::rgb(0x67, 0xe8, 0xf9),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_cycle_matches_web_workbench() {
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.next(), ThemeMode::HighContrast);
        assert_eq!(ThemeMode::HighContrast.next(), ThemeMode::Dark);
    }

    #[test]
    fn dark_palette_matches_css_tokens() {
        let dark = ThemeMode::Dark.palette();
        assert_eq!(dark.bg_canvas.to_hex(), "#13151a");
        assert_eq!(dark.bg_surface.to_hex(), "#181b21");
        assert_eq!(dark.bg_editor.to_hex(), "#15181e");
        assert_eq!(dark.accent.to_hex(), "#3b82f6");
        assert_eq!(dark.syntax.keyword.to_hex(), "#c792ea");
    }

    #[test]
    fn light_and_hc_palettes_match_css_tokens() {
        let light = ThemeMode::Light.palette();
        assert_eq!(light.bg_editor.to_hex(), "#ffffff");
        assert_eq!(light.accent.to_hex(), "#2563eb");

        let hc = ThemeMode::HighContrast.palette();
        assert_eq!(hc.bg_canvas.to_hex(), "#000000");
        assert_eq!(hc.accent.to_hex(), "#38bdf8");
    }
}
