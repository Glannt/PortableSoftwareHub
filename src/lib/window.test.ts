import { describe, expect, it } from 'vitest';
import { computeWindowSize } from './window';

describe('computeWindowSize', () => {
  it('uses 80% width but a shorter 16:9 height on a 1080p work area', () => {
    // work area đã trừ taskbar: 1920x1032 thay vì 1920x1080
    expect(computeWindowSize({ width: 1920, height: 1032 }, 1)).toEqual({
      width: 1440,
      height: 810,
    });
  });

  it('caps at 1440 logical width and 900 logical height', () => {
    expect(computeWindowSize({ width: 2560, height: 1392 }, 1)).toEqual({
      width: 1440,
      height: 810,
    });
  });

  it('honors the 900x600 minimum on a typical laptop and stays shorter than the screen', () => {
    const size = computeWindowSize({ width: 1366, height: 720 }, 1);
    expect(size.width).toBeGreaterThanOrEqual(900);
    expect(size.height).toBeGreaterThanOrEqual(600);
    expect(size.height).toBeLessThan(720);
  });

  it('never overflows a small work area, even below the requested minimum', () => {
    const size = computeWindowSize({ width: 800, height: 560 }, 1);
    expect(size.width).toBeLessThanOrEqual(800 - 32);
    expect(size.height).toBeLessThanOrEqual(560 - 32);
  });

  it('returns physical pixels at 125% Windows scaling', () => {
    // 1536x826 logical work area → 1229x691 logical window → 1536x863 physical
    const size = computeWindowSize({ width: 1920, height: 1032 }, 1.25);
    expect(size.width).toBeLessThanOrEqual(1920 - 32 * 1.25);
    expect(size.height).toBeLessThanOrEqual(1032 - 32 * 1.25);
    expect(size.width / 1.25).toBeGreaterThanOrEqual(900);
  });

  it('returns physical pixels at 200% Windows scaling', () => {
    const size = computeWindowSize({ width: 3840, height: 2112 }, 2);
    expect(size).toEqual({ width: 2880, height: 1620 });
  });
});
