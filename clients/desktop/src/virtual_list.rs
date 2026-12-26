//! Pure row-height geometry (retained from the pre-GPUI client; the viewport
//! now uses GPUI's `v_virtual_list` which owns the same math).

/// `starts[i]` is where row `i` begins; `starts[len]` is the total height.
pub fn cumulative(heights: &[f32]) -> Vec<f32> {
    let mut starts = Vec::with_capacity(heights.len() + 1);
    starts.push(0.0);
    for height in heights {
        let last = *starts.last().unwrap_or(&0.0);
        starts.push(last + height);
    }
    starts
}

/// The half-open row range intersecting `[view_min, view_max)`.
pub fn visible_range(starts: &[f32], len: usize, view_min: f32, view_max: f32) -> std::ops::Range<usize> {
    if len == 0 || starts.len() <= len {
        return 0..0;
    }
    let first = starts
        .partition_point(|&start| start <= view_min)
        .saturating_sub(1);
    let last = starts.partition_point(|&start| start < view_max).min(len);
    first.min(last)..last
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
        assert_eq!(visible_range(&starts, 3, 25.0, 41.0), 1..3);
        assert_eq!(visible_range(&starts, 0, 0.0, 10.0), 0..0);
    }
}
