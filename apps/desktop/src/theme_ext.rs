use gpui_kit::component::theme::{Theme, ThemeMode as KitThemeMode};
use gpui_kit::{App, Hsla, Rgba, Window, rgba};
use oxide_theme::{LeThemePalette, RgbaColor, ThemeMode};

pub fn color(c: RgbaColor) -> Rgba {
    rgba(c.to_rgba_u32())
}

pub fn hsla(c: RgbaColor) -> Hsla {
    rgba(c.to_rgba_u32()).into()
}

pub fn sync_gpui_kit_theme(
    mode: ThemeMode,
    palette: &LeThemePalette,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let kit_mode = match mode {
        ThemeMode::Light => KitThemeMode::Light,
        ThemeMode::Dark | ThemeMode::HighContrast => KitThemeMode::Dark,
    };
    Theme::change(kit_mode, window, cx);
    let theme = Theme::global_mut(cx);
    theme.background = hsla(palette.bg_canvas);
    theme.foreground = hsla(palette.text_primary);
    theme.muted = hsla(palette.bg_elevated);
    theme.muted_foreground = hsla(palette.text_muted);
    theme.border = hsla(palette.border);
    theme.input = hsla(palette.border_strong);
    theme.primary = hsla(palette.accent);
    theme.primary_foreground = hsla(palette.accent_fg);
    theme.secondary = hsla(palette.bg_surface);
    theme.secondary_foreground = hsla(palette.text_secondary);
    theme.accent = hsla(palette.accent_soft);
    theme.accent_foreground = hsla(palette.text_primary);
    theme.danger = hsla(palette.danger);
    theme.warning = hsla(palette.warning);
    theme.success = hsla(palette.success);
    theme.list_hover = hsla(palette.bg_hover);
    theme.list_active = hsla(palette.bg_active);
}
