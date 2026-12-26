//! Crisp opaque dark-obsidian palette and GPUI Component theme registration.
//!
//! No translucent backdrop filters, no stacked glass layers: every surface is
//! an opaque fill with a clean 1 px border, which keeps DirectX 11 rendering
//! single-pass and cheap on integrated GPUs.

use std::sync::OnceLock;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, rgb, px};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub panel: Hsla,
    pub hover: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub bubble_user: Hsla,
    pub bubble_ai: Hsla,
    pub border: Hsla,
    pub code_bg: Hsla,
    pub code_text: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub comment: Hsla,
    pub number: Hsla,
    pub gold: Hsla,
    pub crimson: Hsla,
    pub quote_bg: Hsla,
    pub reasoning_bg: Hsla,
    pub reasoning: Hsla,
    pub math: Hsla,
    pub error: Hsla,
    pub ok: Hsla,
}

pub const BODY_SIZE: f32 = 15.0;
pub const SMALL_SIZE: f32 = 12.0;

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn make_palette() -> Palette {
    Palette {
        bg: c(0x0f1116),
        panel: c(0x161920),
        hover: c(0x212631),
        text: c(0xe6e8ee),
        muted: c(0x8b93a7),
        accent: c(0x7c9cf5),
        accent_soft: c(0x2a334d),
        bubble_user: c(0x3d377a),
        bubble_ai: c(0x1c2029),
        border: c(0x272c38),
        code_bg: c(0x0b0d12),
        code_text: c(0xd6dae4),
        keyword: c(0xc79aea),
        string: c(0x9ae6b4),
        comment: c(0x667086),
        number: c(0xf2b16c),
        gold: c(0xf5c45b),
        crimson: c(0xf25a5f),
        quote_bg: c(0x181d2b),
        reasoning_bg: c(0x151822),
        reasoning: c(0x9aa4c0),
        math: c(0x8fd3b6),
        error: c(0xf2716c),
        ok: c(0x5cd18b),
    }
}

/// The one palette every widget reads.
pub fn palette() -> &'static Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    PALETTE.get_or_init(make_palette)
}

/// Applies the obsidian dark theme to GPUI Component. Call once, after
/// `gpui_kit::init`.
pub fn install(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let p = *palette();
    Theme::update(cx, |theme| {
        theme.font_size = px(BODY_SIZE);
        theme.radius = px(8.);
        let colors = &mut theme.colors;
        colors.background = p.bg;
        colors.foreground = p.text;
        colors.border = p.border;
        colors.input = p.border;
        colors.primary = p.accent;
        colors.primary_foreground = p.bg;
        colors.primary_hover = p.accent;
        colors.primary_active = p.accent;
        colors.muted = p.hover;
        colors.muted_foreground = p.muted;
        colors.secondary = p.panel;
        colors.secondary_hover = p.hover;
        colors.secondary_foreground = p.text;
        colors.sidebar = p.panel;
        colors.sidebar_border = p.border;
        colors.sidebar_foreground = p.text;
        colors.sidebar_accent = p.hover;
        colors.sidebar_accent_foreground = p.text;
        colors.title_bar = p.panel;
        colors.title_bar_border = p.border;
        colors.popover = p.panel;
        colors.popover_foreground = p.text;
        colors.list = p.panel;
        colors.list_hover = p.hover;
        colors.list_active = p.accent_soft;
        colors.list_active_border = p.accent;
        colors.danger = p.error;
        colors.danger_foreground = p.bg;
        colors.success = p.ok;
        colors.warning = p.gold;
    });
}
