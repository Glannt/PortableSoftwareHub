export interface MonitorExtent {
  width: number;
  height: number;
}

/** Kích thước trả về LUÔN là physical pixel để setSize(PhysicalSize) không bị scale lại lần hai. */
export interface WindowSize {
  width: number;
  height: number;
}

const WIDTH_RATIO = 0.8;
const HEIGHT_RATIO = 9 / 16; // 16:9 — cao hơn mức tối thiểu nhưng ngắn hơn 80% chiều cao màn hình
const MIN_LOGICAL_WIDTH = 900;
const MIN_LOGICAL_HEIGHT = 600;
const MAX_LOGICAL_WIDTH = 1440;
const MAX_LOGICAL_HEIGHT = 900;
const EDGE_MARGIN_LOGICAL = 32;

/**
 * Tính kích thước cửa sổ từ **work area** của monitor (physical pixel, đã trừ taskbar).
 *
 * - logical width  = clamp(900, 80% work area, 1440)
 * - logical height = clamp(600, width × 9/16, 900)  → ngắn hơn 80% chiều cao
 * - cả hai đều bị clamp theo work area trừ 32px, nên không bao giờ tràn viền.
 * - kết quả nhân lại scaleFactor để ra physical pixel, dùng với PhysicalSize.
 */
export function computeWindowSize(
  workArea: MonitorExtent,
  scaleFactor: number,
): WindowSize {
  const scale = Number.isFinite(scaleFactor) && scaleFactor > 0 ? scaleFactor : 1;
  const logicalWidth = workArea.width / scale;
  const logicalHeight = workArea.height / scale;
  const boundWidth = Math.max(320, logicalWidth - EDGE_MARGIN_LOGICAL);
  const boundHeight = Math.max(240, logicalHeight - EDGE_MARGIN_LOGICAL);

  const targetWidth = Math.min(
    Math.max(MIN_LOGICAL_WIDTH, Math.round(logicalWidth * WIDTH_RATIO)),
    MAX_LOGICAL_WIDTH,
    boundWidth,
  );
  const targetHeight = Math.min(
    Math.max(MIN_LOGICAL_HEIGHT, Math.round(targetWidth * HEIGHT_RATIO)),
    MAX_LOGICAL_HEIGHT,
    boundHeight,
  );

  return {
    width: Math.max(160, Math.floor(targetWidth * scale)),
    height: Math.max(120, Math.floor(targetHeight * scale)),
  };
}
