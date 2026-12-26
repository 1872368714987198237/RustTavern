#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

//! RustTavern desktop client: a pure-Rust native window over `rusttavern`'s
//! `/api/v1` (Zed GPUI + gpui-kit, DirectX 11 on Windows / Metal on macOS,
//! zero WebView, zero browser engine).

extern crate gpui_kit as gpui;

mod api;
mod coalesce;
mod config;
mod highlight;
mod markdown;
mod model;
mod server_launcher;
mod sse;
mod theme;
mod ui;
#[cfg(test)]
mod virtual_list;

use gpui_kit::*;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            // Must run before any component-backed view exists.
            gpui_kit::init(cx);
            theme::install(cx);

            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("RustTavern".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1180.), px(780.)),
                    cx,
                ))),
                window_min_size: Some(size(px(760.), px(480.))),
                app_id: Some("rusttavern-desktop".into()),
                ..Default::default()
            };
            // `open_window` wraps the view in the Kit Root so dialogs, sheets,
            // notifications and menus work.
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| ui::AppView::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
