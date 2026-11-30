import { describe, expect, it } from 'vitest';
import { call, normalizeError } from './ipc';

describe('normalizeError', () => {
  it('keeps a structured backend error', () => {
    const dto = { code: 'E-SCAN-001', message: 'Không truy cập được', retryable: true };
    expect(normalizeError(dto)).toEqual(dto);
  });

  it('wraps a plain Error into the UI fallback code', () => {
    expect(normalizeError(new Error('boom')).code).toBe('E-UI-000');
  });

  it('handles unknown values', () => {
    expect(normalizeError(null).retryable).toBe(false);
  });
});

describe('call', () => {
  it('returns a structured E-UI-000 result instead of throwing when Tauri IPC is missing', async () => {
    const result = await call('noop');
    expect(result.ok).toBe(false);
    if (!result.ok) {
      expect(result.error.code).toBe('E-UI-000');
      expect(result.error.retryable).toBe(false);
    }
  });
});
