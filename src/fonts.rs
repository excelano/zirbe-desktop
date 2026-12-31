// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{FontId, TextStyle, Ui};

/// The font of anything a person wrote. On Windows it draws emoji in colour
/// with Segoe UI Emoji, which the window's own icons go without because it
/// would recolour them.
pub fn written(size: f32) -> FontId {
    #[cfg(target_os = "windows")]
    if windows::installed() {
        return FontId::new(size, windows::family());
    }
    FontId::proportional(size)
}

pub fn written_body(ui: &Ui) -> FontId {
    written(TextStyle::Body.resolve(ui.style()).size)
}

#[cfg(target_os = "windows")]
pub use windows::install;

#[cfg(target_os = "windows")]
mod windows {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};

    const EMOJI: &str = "Segoe UI Emoji";
    static INSTALLED: AtomicBool = AtomicBool::new(false);

    pub fn installed() -> bool {
        INSTALLED.load(Ordering::Relaxed)
    }

    pub fn family() -> FontFamily {
        FontFamily::Name("written".into())
    }

    pub fn install(ctx: &Context) {
        let folder =
            std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from);
        let Ok(emoji) = std::fs::read(folder.join(r"Fonts\seguiemj.ttf")) else {
            return;
        };
        let mut fonts = FontDefinitions::default();
        fonts
            .font_data
            .insert(EMOJI.into(), Arc::new(FontData::from_owned(emoji)));
        let mut order = fonts.families[&FontFamily::Proportional].clone();
        order.insert(1, EMOJI.into());
        fonts.families.insert(family(), order);
        ctx.set_fonts(fonts);
        INSTALLED.store(true, Ordering::Relaxed);
    }
}
