//! Window layout: sidebar, top bar, message viewport, composer, modals.

mod composer;
mod interactive;
mod settings;
mod sidebar;
mod topbar;
mod viewport;

use egui::{Context, Ui};

use crate::model::App;
use crate::theme::{self, Theme};

pub fn draw(app: &mut App, ctx: &Context) {
    let theme = theme::get();
    // Top and bottom first, so the side panel stops at both of them.
    topbar::draw(app, ctx, theme);
    composer::draw(app, ctx, theme);
    sidebar::draw(app, ctx, theme);
    if app.panel {
        interactive::draw(app, ctx, theme);
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(theme.bg))
        .show(ctx, |ui| viewport::draw(app, ui, theme));
    settings::draw(app, ctx, theme);
}

/// A muted section caption.
fn caption(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(10.0);
    ui.label(
        egui::RichText::new(text)
            .small()
            .color(theme.muted)
            .strong(),
    );
}

/// A rounded pill button; the accent one marks what is in use.
fn pill(ui: &mut Ui, theme: &Theme, text: &str, accent: bool) -> egui::Response {
    let (fill, color) = if accent {
        (theme.accent_soft, theme.accent)
    } else {
        (theme.hover, theme.text)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(text).size(theme.small).color(color))
            .fill(fill)
            .stroke(egui::Stroke::NONE)
            .corner_radius(14.0),
    )
}
