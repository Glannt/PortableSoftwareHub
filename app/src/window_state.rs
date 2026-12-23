//! Lưu và khôi phục vị trí, kích thước cửa sổ chính (`window.toml`).
//! Mọi số đo là pixel vật lý.

use crate::{
    error::{AppError, AppResult},
    window_layout::compute_window_size,
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub maximized: bool,
}

/// Vùng làm việc của một màn hình.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

const MIN_LOGICAL: (f64, f64) = (900.0, 600.0);
/// Phần còn thấy được tối thiểu để vẫn nắm kéo được thanh tiêu đề.
const MIN_VISIBLE: (i64, i64) = (120, 40);

/// Tệp không có hoặc hỏng thì trả `None`: lần mở sau dùng vị trí mặc định.
pub fn load(path: &Path) -> Option<WindowState> {
    toml::from_str(&fs::read_to_string(path).ok()?).ok()
}

pub fn save(path: &Path, s: &WindowState) -> AppResult<()> {
    let content = toml::to_string(s)
        .map_err(|e| AppError::Config(format!("serialize window state failed: {e}")))?;
    Ok(write_whole(path, &content)?)
}

/// Ghi tệp tạm, đẩy xuống đĩa rồi đổi tên: mất điện lúc nào cũng còn nguyên bản cũ hoặc bản mới.
pub(crate) fn write_whole(path: &Path, content: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}

pub fn place(
    saved: Option<WindowState>,
    monitors: &[MonitorRect],
    primary: MonitorRect,
) -> WindowState {
    let Some(s) = saved else {
        let (width, height) = compute_window_size((primary.width, primary.height), primary.scale);
        return centered(width, height, primary, false);
    };
    match monitors.iter().find(|m| is_visible_on(&s, m)) {
        Some(m) => {
            let (width, height) = clamp_size(s.width, s.height, m);
            WindowState { width, height, ..s }
        }
        None => {
            let (width, height) = clamp_size(s.width, s.height, &primary);
            centered(width, height, primary, s.maximized)
        }
    }
}

/// Còn nắm kéo được cửa sổ trên ít nhất một màn hình. Cửa sổ bị kẹt lúc thu nhỏ nằm ở -32000.
pub fn is_reachable(s: &WindowState, monitors: &[MonitorRect]) -> bool {
    monitors.iter().any(|m| is_visible_on(s, m))
}

fn is_visible_on(s: &WindowState, m: &MonitorRect) -> bool {
    let overlap = |a: i32, a_len: u32, b: i32, b_len: u32| {
        let start = i64::from(a).max(i64::from(b));
        let end = (i64::from(a) + i64::from(a_len)).min(i64::from(b) + i64::from(b_len));
        end - start
    };
    overlap(s.x, s.width, m.x, m.width) >= MIN_VISIBLE.0
        && overlap(s.y, s.height, m.y, m.height) >= MIN_VISIBLE.1
}

fn clamp_size(width: u32, height: u32, m: &MonitorRect) -> (u32, u32) {
    let scale = if m.scale.is_finite() && m.scale > 0.0 {
        m.scale
    } else {
        1.0
    };
    let min_w = (MIN_LOGICAL.0 * scale).round() as u32;
    let min_h = (MIN_LOGICAL.1 * scale).round() as u32;
    (
        width.max(min_w).min(m.width),
        height.max(min_h).min(m.height),
    )
}

fn centered(width: u32, height: u32, m: MonitorRect, maximized: bool) -> WindowState {
    WindowState {
        width,
        height,
        x: m.x + (m.width.saturating_sub(width) / 2) as i32,
        y: m.y + (m.height.saturating_sub(height) / 2) as i32,
        maximized,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_layout::compute_window_size;

    const M: MonitorRect = MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
        scale: 1.0,
    };

    fn saved(width: u32, height: u32, x: i32, y: i32, maximized: bool) -> Option<WindowState> {
        Some(WindowState {
            width,
            height,
            x,
            y,
            maximized,
        })
    }

    #[test]
    fn place_first_launch_centers_on_primary() {
        let s = place(None, &[M], M);
        let (w, h) = compute_window_size((1920, 1040), 1.0);
        assert_eq!((s.width, s.height), (w, h));
        assert_eq!(s.x, ((1920 - w) / 2) as i32);
        assert_eq!(s.y, ((1040 - h) / 2) as i32);
        assert!(!s.maximized);
    }

    #[test]
    fn place_restores_saved_rect() {
        assert_eq!(
            Some(place(saved(1000, 700, 100, 80, false), &[M], M)),
            saved(1000, 700, 100, 80, false)
        );
    }

    #[test]
    fn place_centers_when_saved_rect_is_off_every_monitor() {
        let s = place(saved(1000, 700, 5000, 5000, false), &[M], M);
        assert_eq!(
            (s.width, s.height, s.x, s.y),
            (1000, 700, (1920 - 1000) / 2, (1040 - 700) / 2)
        );
    }

    #[test]
    fn a_window_stuck_where_windows_parks_minimized_ones_is_not_reachable() {
        let left = MonitorRect { x: -1920, ..M };
        for (x, y, reachable) in [
            (100, 80, true),
            (-1900, 80, true),
            (-8, -8, true),
            (-32000, -32000, false),
        ] {
            let window = saved(1000, 700, x, y, false).unwrap();
            assert_eq!(is_reachable(&window, &[M, left]), reachable, "{x} {y}");
        }
    }

    #[test]
    fn place_clamps_size_to_monitor_and_min() {
        let big = place(saved(4000, 3000, 0, 0, false), &[M], M);
        assert_eq!((big.width, big.height), (1920, 1040));

        let hi_dpi = MonitorRect {
            width: 3840,
            height: 2080,
            scale: 2.0,
            ..M
        };
        let small = place(saved(200, 100, 100, 100, false), &[hi_dpi], hi_dpi);
        assert_eq!((small.width, small.height), (1800, 1200));
    }

    #[test]
    fn maximized_close_keeps_last_normal_rect() {
        assert_eq!(
            Some(place(saved(1000, 700, 100, 80, true), &[M], M)),
            saved(1000, 700, 100, 80, true)
        );
    }

    #[test]
    fn save_then_load_round_trips_and_bad_files_load_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.toml");
        assert_eq!(load(&path), None);

        let state = saved(1000, 700, -8, 80, true).unwrap();
        save(&path, &state).unwrap();
        assert_eq!(load(&path), Some(state));

        std::fs::write(&path, "width = \"oops\"").unwrap();
        assert_eq!(load(&path), None);
    }
}
