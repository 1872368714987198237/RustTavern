//! A variable-height list that only lays out the rows in view.
//!
//! Row heights come from the last frame that drew them (an estimate until
//! then), which keeps a thousand-message chat at frame cost proportional to
//! the screen, not to the history.

use egui::{Pos2, Rect, Ui, UiBuilder, vec2};

#[derive(Debug, Default)]
pub struct RowList {
    heights: Vec<f32>,
}

impl RowList {
    /// Draws `len` rows inside the current (scrolling) `ui`.
    pub fn show<R>(
        &mut self,
        ui: &mut Ui,
        len: usize,
        estimate: impl Fn(usize) -> f32,
        mut add: impl FnMut(&mut Ui, usize) -> R,
    ) {
        self.heights.resize_with(len, || 0.0);
        for (row, height) in self.heights.iter_mut().enumerate() {
            if *height <= 0.0 {
                *height = estimate(row).max(1.0);
            }
        }
        let starts = cumulative(&self.heights);
        let total = starts[len];
        let width = ui.available_width();
        ui.allocate_space(vec2(width, total));

        let clip = ui.clip_rect();
        let first = starts
            .partition_point(|&start| start <= clip.min.y)
            .saturating_sub(1);
        let last = starts.partition_point(|&start| start < clip.max.y);
        let left = ui.max_rect().left();
        for row in first..last.min(len) {
            let rect =
                Rect::from_min_size(Pos2::new(left, starts[row]), vec2(width, self.heights[row]));
            let drawn = ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(row), |ui| {
                add(ui, row)
            });
            let measured = drawn.response.rect.height();
            if measured > 0.0 && rect.top() >= clip.min.y - 1.0 {
                self.heights[row] = measured;
            }
        }
    }
}

/// `starts[i]` is where row `i` begins; `starts[len]` is the total height.
fn cumulative(heights: &[f32]) -> Vec<f32> {
    let mut starts = Vec::with_capacity(heights.len() + 1);
    starts.push(0.0);
    for height in heights {
        starts.push(starts[last(&starts)] + height);
    }
    starts
}

fn last(values: &[f32]) -> usize {
    values.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cumulative_offsets_and_the_visible_range() {
        let starts = cumulative(&[10.0, 30.0, 10.0]);
        assert_eq!(starts, vec![0.0, 10.0, 40.0, 50.0]);
        let first = starts.partition_point(|&s| s <= 25.0) - 1;
        let last = starts.partition_point(|&s| s < 41.0);
        assert_eq!((first, last), (1, 3));
    }
}
