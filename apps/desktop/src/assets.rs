use gpui_kit::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets"]
struct EmbeddedDesktopAssets;

/// Combines Oxide's 56 Lucide & brand SVGs with gpui-kit's built-in component assets.
pub struct CombinedAssets;

impl AssetSource for CombinedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(file) = EmbeddedDesktopAssets::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = EmbeddedDesktopAssets::iter()
            .filter(|p| p.starts_with(path))
            .map(Into::into)
            .collect();
        if let Ok(mut kit_items) = gpui_kit::assets::Assets.list(path) {
            items.append(&mut kit_items);
        }
        Ok(items)
    }
}
