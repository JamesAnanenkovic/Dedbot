//! Embedded typefaces (SIL Open Font License, see `gui/assets/fonts`): one for
//! the interface, one for Death's words and one for the knight's.

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontTweak};

const DEATH: &str = "death";
const KNIGHT: &str = "knight";

pub fn death() -> FontFamily {
    FontFamily::Name(DEATH.into())
}

pub fn knight() -> FontFamily {
    FontFamily::Name(KNIGHT.into())
}

/// Must run before the first frame: the named families panic if missing.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8], scale: f32| {
        let data = FontData::from_static(bytes).tweak(FontTweak { scale, ..Default::default() });
        fonts.font_data.insert(name.to_owned(), data.into());
    };
    add("ui", include_bytes!("../assets/fonts/EBGaramond[wght].ttf"), 1.15);
    add(DEATH, include_bytes!("../assets/fonts/IMFeENrm28P.ttf"), 1.0);
    add(KNIGHT, include_bytes!("../assets/fonts/Almendra-Regular.ttf"), 1.0);

    // egui's own fonts stay behind ours for any missing symbol.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .expect("default family")
        .insert(0, "ui".to_owned());
    for (family, name) in [(death(), DEATH), (knight(), KNIGHT)] {
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.clone());
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}
