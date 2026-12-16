import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import { useAppStore } from './app';
import type {
  ProviderCapabilitiesDTO,
  ProviderDescriptorDTO,
} from '@/lib/types';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

function mockInvoke(handler: (command: string, args: Record<string, unknown>) => unknown): void {
  invokeMock.mockImplementation((command, args) =>
    Promise.resolve(handler(command, (args ?? {}) as Record<string, unknown>)) as never,
  );
}

function capabilities(): ProviderCapabilitiesDTO {
  return {
    search: false,
    listInstalled: false,
    resolveVersion: false,
    listReleases: false,
    download: false,
    install: false,
    update: true,
    uninstall: false,
    verifySignature: false,
  };
}

function provider(): ProviderDescriptorDTO {
  return {
    id: 'winget',
    code: 'winget',
    displayName: 'WinGet',
    kind: 'builtin',
    trustLevel: 'official',
    enabled: true,
    capabilities: capabilities(),
    grantedCapabilities: [],
    adapterVersion: '1',
  };
}

describe('M3 provider store', () => {
  beforeEach(() => {
    // Mô phỏng WebView của Tauri để IPC guard trong call() cho phép invoke mock.
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    setActivePinia(createPinia());
    invokeMock.mockReset();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('updates local grant state after backend confirms the grant', async () => {
    mockInvoke((command) => {
      if (command === 'provider_set_grant') return undefined;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();
    store.providers = [provider()];

    const ok = await store.setProviderGrant('winget', 'update', true);

    expect(ok).toBe(true);
    expect(store.providers[0]?.grantedCapabilities).toEqual(['update']);
    expect(invokeMock).toHaveBeenCalledWith('provider_set_grant', {
      request: { providerId: 'winget', capability: 'update', allowed: true },
    });
  });
});
