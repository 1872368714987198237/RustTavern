//! RustTavern desktop client: a pure-Rust native window (egui + OpenGL, no
//! WebView, no browser engine) over the `rusttavern` server's `/api/v1`.

mod api;
mod config;
mod highlight;
mod markdown;
mod model;
mod server_launcher;
mod sse;
mod theme;
mod ui;
mod virtual_list;

use std::time::Duration;

use eframe::egui;
use model::App;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustTavern")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "RustTavern",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    )
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.poll() {
            // Streaming replies arrive between frames; wake up for them.
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        ui::draw(self, ctx);
    }
}
