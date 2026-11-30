//! Tính kích thước cửa sổ theo work area của monitor (đã trừ taskbar).
//! Dùng cho fallback Rust khi JS/WebView chưa kịp set size.

const WIDTH_RATIO: f64 = 0.8;
const HEIGHT_RATIO: f64 = 9.0 / 16.0;
const MIN_LOGICAL_WIDTH: f64 = 900.0;
const MIN_LOGICAL_HEIGHT: f64 = 600.0;
const MAX_LOGICAL_WIDTH: f64 = 1440.0;
const MAX_LOGICAL_HEIGHT: f64 = 900.0;
const EDGE_MARGIN_LOGICAL: f64 = 32.0;

/// Trả về kích thước **physical pixel**, tương đương `computeWindowSize()` trong `src/lib/window.ts`.
pub fn compute_window_size(work_area: (u32, u32), scale_factor: f64) -> (u32, u32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let logical_width = work_area.0 as f64 / scale;
    let logical_height = work_area.1 as f64 / scale;
    let bound_width = (logical_width - EDGE_MARGIN_LOGICAL).max(320.0);
    let bound_height = (logical_height - EDGE_MARGIN_LOGICAL).max(240.0);

    let target_width = (logical_width * WIDTH_RATIO)
        .round()
        .clamp(MIN_LOGICAL_WIDTH, MAX_LOGICAL_WIDTH)
        .min(bound_width);
    let target_height = (target_width * HEIGHT_RATIO)
        .round()
        .clamp(MIN_LOGICAL_HEIGHT, MAX_LOGICAL_HEIGHT)
        .min(bound_height);

    (
        (target_width * scale).floor().max(160.0) as u32,
        (target_height * scale).floor().max(120.0) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_80_percent_width_and_shorter_16_by_9_height() {
        assert_eq!(compute_window_size((1920, 1032), 1.0), (1440, 810));
    }

    #[test]
    fn never_overflows_the_work_area() {
        let (w, h) = compute_window_size((800, 560), 1.0);
        assert!(w <= 800 - 32 && h <= 560 - 32);
    }

    #[test]
    fn converts_logical_limits_to_physical_pixels() {
        let (w, h) = compute_window_size((3840, 2112), 2.0);
        assert_eq!((w, h), (2880, 1620));
    }
}
