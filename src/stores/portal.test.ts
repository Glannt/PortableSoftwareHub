import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import { usePortalStore } from './portal';
import { formatExpiry, portalErrorMessage, productActions, type ProductView } from '@/lib/portal';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const invokeMock = vi.mocked(invoke);

function product(flags: Partial<ProductView>): ProductView {
  return {
    id: 'acc-soft',
    displayName: 'Sổ Cái',
    canInstall: false,
    canUpdate: false,
    canOpen: false,
    ...flags,
  };
}

describe('portal helpers', () => {
  it('maps portal error codes to neutral Vietnamese text', () => {
    expect(portalErrorMessage('PORTAL_LOGIN_FAILED', 'x')).toBe('Sai tài khoản hoặc mật khẩu.');
    expect(portalErrorMessage('PORTAL_INSTALL_FAILED', 'x')).toContain('Cài đặt không hoàn tất');
    expect(portalErrorMessage('E-VAL-001', 'Chưa có bộ cài cho Windows.')).toBe(
      'Chưa có bộ cài cho Windows.',
    );
  });

  it('shows buttons only for the can* flags', () => {
    expect(productActions(product({}))).toEqual([]);
    expect(productActions(product({ canInstall: true }))).toEqual(['install']);
    expect(productActions(product({ canUpdate: true, canOpen: true }))).toEqual(['update', 'open']);
  });

  it('formats a missing or bad expiry as a dash', () => {
    expect(formatExpiry(null)).toBe('—');
    expect(formatExpiry('not a date')).toBe('—');
    expect(formatExpiry('2026-12-21T00:00:00+00:00')).not.toBe('—');
  });
});

describe('usePortalStore', () => {
  beforeEach(() => {
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    setActivePinia(createPinia());
    invokeMock.mockReset();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('sends the password once and keeps it nowhere in state', async () => {
    invokeMock.mockResolvedValue({ accountId: 'ann', displayName: 'Ann', products: [] } as never);
    const store = usePortalStore();
    expect(await store.login('ann', 'pw-secret')).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('portal_login', {
      accountId: 'ann',
      password: 'pw-secret',
    });
    expect(JSON.stringify(store.$state)).not.toContain('pw-secret');
    expect(store.view.accountId).toBe('ann');
    expect(store.busy).toBeNull();
  });

  it('turns a failed login into a neutral message', async () => {
    invokeMock.mockRejectedValue({
      code: 'PORTAL_LOGIN_LOCKED',
      message: 'raw',
      retryable: false,
    } as never);
    const store = usePortalStore();
    expect(await store.login('ann', 'pw')).toBe(false);
    expect(store.error).toBe('Đăng nhập tạm thời bị khóa. Hãy thử lại sau.');
  });

  it('marks the product as installing while portal_install runs', async () => {
    let finish: (v: unknown) => void = () => {};
    invokeMock.mockReturnValue(new Promise((r) => (finish = r)) as never);
    const store = usePortalStore();
    const pending = store.install('acc-soft');
    expect(store.busy).toBe('install:acc-soft');
    finish({ products: [] });
    await pending;
    expect(store.busy).toBeNull();
  });
});
