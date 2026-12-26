//! Dark glass theme (Cherry Studio / 猫箱: near-black panels, violet user
//! bubbles, slate assistant bubbles) and the CJK fonts egui needs.

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};

pub const BODY: f32 = 15.5;
const BOLD: &str = "tt-bold";

#[derive(Debug, Clone)]
pub struct Theme {
    pub bg: Color32,
    pub panel: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub bubble_user: Color32,
    pub bubble_ai: Color32,
    pub border: Color32,
    pub code_bg: Color32,
    pub code_text: Color32,
    /// Syntax colours of code blocks.
    pub keyword: Color32,
    pub string: Color32,
    pub comment: Color32,
    pub number: Color32,
    /// Dice: a natural 20 / a critical success, a natural 1 / a fumble.
    pub gold: Color32,
    pub crimson: Color32,
    pub quote_bg: Color32,
    pub reasoning_bg: Color32,
    pub reasoning: Color32,
    pub math: Color32,
    pub error: Color32,
    pub ok: Color32,
    pub body: f32,
    pub small: f32,
}

fn palette() -> Theme {
    Theme {
        bg: Color32::from_rgb(0x0f, 0x11, 0x16),
        panel: Color32::from_rgb(0x16, 0x19, 0x20),
        hover: Color32::from_rgb(0x21, 0x26, 0x31),
        text: Color32::from_rgb(0xe6, 0xe8, 0xee),
        muted: Color32::from_rgb(0x8b, 0x93, 0xa7),
        accent: Color32::from_rgb(0x7c, 0x9c, 0xf5),
        accent_soft: Color32::from_rgb(0x2a, 0x33, 0x4d),
        bubble_user: Color32::from_rgb(0x3d, 0x37, 0x7a),
        bubble_ai: Color32::from_rgb(0x1c, 0x20, 0x29),
        border: Color32::from_rgb(0x27, 0x2c, 0x38),
        code_bg: Color32::from_rgb(0x0b, 0x0d, 0x12),
        code_text: Color32::from_rgb(0xd6, 0xda, 0xe4),
        keyword: Color32::from_rgb(0xc7, 0x9a, 0xea),
        string: Color32::from_rgb(0x9a, 0xe6, 0xb4),
        comment: Color32::from_rgb(0x66, 0x70, 0x86),
        number: Color32::from_rgb(0xf2, 0xb1, 0x6c),
        gold: Color32::from_rgb(0xf5, 0xc4, 0x5b),
        crimson: Color32::from_rgb(0xf2, 0x5a, 0x5f),
        quote_bg: Color32::from_rgb(0x18, 0x1d, 0x2b),
        reasoning_bg: Color32::from_rgb(0x15, 0x18, 0x22),
        reasoning: Color32::from_rgb(0x9a, 0xa4, 0xc0),
        math: Color32::from_rgb(0x8f, 0xd3, 0xb6),
        error: Color32::from_rgb(0xf2, 0x71, 0x6c),
        ok: Color32::from_rgb(0x5c, 0xd1, 0x8b),
        body: BODY,
        small: 12.5,
    }
}

impl Theme {
    pub fn bold_family(&self) -> &'static str {
        BOLD
    }

    pub fn bold(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(BOLD.into()))
    }
}

/// The one theme every widget reads.
pub fn get() -> &'static Theme {
    static THEME: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
    THEME.get_or_init(palette)
}

/// (path, face index in the collection). First existing pair wins.
const CJK_REGULAR: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\msyh.ttc", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
    ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ("/System/Library/Fonts/PingFang.ttc", 0),
];
const CJK_BOLD: &[(&str, u32)] = &[
    ("C:\\Windows\\Fonts\\msyhbd.ttc", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc", 2),
];

fn first_face(candidates: &[(&str, u32)]) -> Option<(Vec<u8>, u32)> {
    candidates
        .iter()
        .find_map(|(path, index)| std::fs::read(path).ok().map(|bytes| (bytes, *index)))
}

fn face(data: Vec<u8>, index: u32) -> FontData {
    let mut font = FontData::from_owned(data);
    font.index = index;
    font
}

/// Adds a CJK face to every text family, so mixed Chinese/English/Latin
/// text never falls to tofu boxes. egui's bundled fonts have no CJK.
pub fn install_fonts(ctx: &egui::Context) {
    let Some((regular, index)) = first_face(CJK_REGULAR) else {
        return;
    };
    let mut fonts = FontDefinitions::default();
    let bold = first_face(CJK_BOLD);
    fonts
        .font_data
        .insert("tt-cjk".to_string(), Arc::new(face(regular, index)));
    if let Some((bytes, index)) = &bold {
        fonts.font_data.insert(
            "tt-cjk-bold".to_string(),
            Arc::new(face(bytes.clone(), *index)),
        );
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            list.push("tt-cjk".to_string());
        }
    }
    // Bold text is set in the CJK bold face first, then the default faces.
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let mut bold_family = Vec::new();
    if bold.is_some() {
        bold_family.push("tt-cjk-bold".to_string());
    }
    bold_family.extend(proportional);
    fonts
        .families
        .insert(FontFamily::Name(BOLD.into()), bold_family);
    ctx.set_fonts(fonts);
}

/// Registers fonts and the dark visual style. Call once at start-up.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = palette().bg;
    style.visuals.window_fill = palette().panel;
    style.visuals.extreme_bg_color = palette().bg;
    style.visuals.faint_bg_color = palette().hover;
    style.visuals.override_text_color = Some(palette().text);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette().border);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette().border);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette().muted);
    style.visuals.widgets.inactive.bg_fill = palette().hover;
    style.visuals.widgets.hovered.bg_fill = palette().accent_soft;
    style.visuals.widgets.active.bg_fill = palette().accent_soft;
    style.visuals.selection.bg_fill = palette().accent_soft;
    style.visuals.selection.stroke.color = palette().text;
    style.text_styles.insert(
        egui::TextStyle::Body,
        FontId::new(BODY, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        FontId::new(BODY, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    ctx.set_style(style);
}
