import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import { useAppStore } from './app';
import type {
  AdoptionRecordDTO,
  MappingSuggestionDTO,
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

function record(): AdoptionRecordDTO {
  return {
    id: 'adp-1',
    installationId: 'inst-1',
    state: 'active',
    grantedCapabilities: ['update'],
    consentedAt: 1_700_000_000_000,
    managementStatus: 'managed',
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

  it('refuses adoption without explicit consent before calling IPC', async () => {
    const store = useAppStore();

    const result = await store.adoptInstallation('inst-1', ['update'], false);

    expect(result).toBeNull();
    expect(store.error?.code).toBe('E-ADP-004');
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('forwards explicit consent and caches the adoption record', async () => {
    mockInvoke((command) => {
      if (command === 'adoption_adopt') return record();
      if (command === 'inventory_list') return [];
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const result = await store.adoptInstallation('inst-1', ['update'], true);

    expect(result).toEqual(record());
    expect(store.adoptions).toEqual([record()]);
    expect(invokeMock).toHaveBeenCalledWith('adoption_adopt', {
      request: { installationId: 'inst-1', capabilities: ['update'], consent: true },
    });
  });
});

describe('UX patch store (targets & mapping suggestion)', () => {
  beforeEach(() => {
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    setActivePinia(createPinia());
    invokeMock.mockReset();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function suggestion(overrides: Partial<MappingSuggestionDTO> = {}): MappingSuggestionDTO {
    return {
      displayName: 'Visual Studio Code',
      reason: 'identifier khớp',
      source: 'identifier',
      score: 0.95,
      ...overrides,
    };
  }

  it('persists scan targets from the normalized backend result', async () => {
    const normalized = ['D:\\Portable', 'E:\\Tools'];
    mockInvoke((command) => {
      if (command === 'scanner_set_targets') return normalized;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const ok = await store.saveScanTargets(['D:\\Portable', 'd:\\portable', 'E:\\Tools']);

    expect(ok).toBe(true);
    expect(store.scanTargets).toEqual(normalized);
    expect(invokeMock).toHaveBeenCalledWith('scanner_set_targets', {
      targets: ['D:\\Portable', 'd:\\portable', 'E:\\Tools'],
    });
  });

  it('checkVersion forwards installationId and caches the source of latest version', async () => {
    const result = {
      installationId: 'inst-1',
      state: 'update_available',
      currentVersion: '2026.1.1',
      latestVersion: '2026.2.0',
      latestSource: 'local',
      strategyIds: [],
      reason: 'Đối chiếu từ release đã lưu local; không gọi network.',
    };
    mockInvoke((command) => {
      if (command === 'version_check') return result;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const actual = await store.checkVersion('inst-1');

    expect(invokeMock).toHaveBeenCalledWith('version_check', { installationId: 'inst-1' });
    expect(actual?.currentVersion).toBe('2026.1.1');
    expect(actual?.latestVersion).toBe('2026.2.0');
    expect(actual?.latestSource).toBe('local');
    expect(store.versionChecks['inst-1']).toEqual(result);
  });

  it('checkVersionWeb forwards installationId and reports web as latest source', async () => {
    const result = {
      installationId: 'inst-1',
      state: 'update_available',
      currentVersion: '2026.1.1',
      latestVersion: '2026.2.0',
      latestSource: 'web',
      strategyIds: [],
      providerId: 'github',
      reason: 'Đối chiếu từ web: https://github.com/microsoft/vscode/releases/tag/2026.2.0',
    };
    mockInvoke((command) => {
      if (command === 'version_check_web') return result;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const actual = await store.checkVersionWeb('inst-1');

    expect(invokeMock).toHaveBeenCalledWith('version_check_web', { installationId: 'inst-1' });
    expect(actual?.latestSource).toBe('web');
    expect(store.versionChecks['inst-1']).toEqual(result);
  });

  it('saveWebUrls persists user-provided URLs and refreshes local config', async () => {
    const mappings = [{ appName: 'Antigravity', url: 'https://example.com/Antigravity-1.8.2.exe' }];
    mockInvoke((command) => {
      if (command === 'provider_set_web_urls') return mappings;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();
    store.providerConfig = {
      allowlist: ['winget.exe'],
      allowFileUrlManifest: false,
      defaultTimeoutMs: 120_000,
      webUrls: [],
    };

    const ok = await store.saveWebUrls(mappings);

    expect(ok).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('provider_set_web_urls', { mappings });
    expect(store.providerConfig?.webUrls).toEqual(mappings);
  });

  it('caches suggestions and applies only suggestions with a real target', async () => {
    mockInvoke((command) => {
      if (command === 'scanner_suggest_mapping') {
        return [suggestion({ applicationId: 'app-1', installationId: 'inst-1' })];
      }
      if (command === 'scanner_set_mapping') return undefined;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const found = await store.suggestMapping('finding-1');
    const ok = await store.applySuggestion('finding-1', found[0]!);

    expect(ok).toBe(true);
    expect(store.mappingSuggestions['finding-1']).toEqual(found);
    expect(invokeMock).toHaveBeenCalledWith('scanner_set_mapping', {
      request: { findingId: 'finding-1', applicationId: 'app-1', installationId: 'inst-1' },
    });
  });

  it('marks suggestion as ready even when no match is found', async () => {
    mockInvoke((command) => {
      if (command === 'scanner_suggest_mapping') return [];
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    await store.suggestMapping('finding-empty');

    expect(store.mappingSuggestions['finding-empty']).toEqual([]);
    expect(store.mappingSuggestionState['finding-empty']).toBe('ready');
  });

  it('marks suggestion as error when IPC fails', async () => {
    invokeMock.mockImplementationOnce(() => Promise.reject(new Error('ipc down')) as never);
    const store = useAppStore();

    await store.suggestMapping('finding-error');

    expect(store.mappingSuggestionState['finding-error']).toBe('error');
    expect(store.error).toBeTruthy();
  });

  it('refuses to apply a catalog-only suggestion', async () => {
    const store = useAppStore();
    const profile = {
      appKey: 'vscode',
      displayName: 'Visual Studio Code',
      installedPaths: ['%APPDATA%\\Code'],
      portablePaths: ['data\\user-data\\User\\'],
      note: 'local catalog',
    };

    const ok = await store.applySuggestion(
      'finding-2',
      suggestion({ source: 'builtin-catalog', score: 0.6, storageProfile: profile }),
    );

    expect(ok).toBe(false);
    expect(store.error?.code).toBe('E-VAL-001');
    expect(invokeMock).not.toHaveBeenCalled();
  });
});

describe('gated update pipeline store', () => {
  beforeEach(() => {
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    setActivePinia(createPinia());
    invokeMock.mockReset();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  const preview = {
    installationId: 'inst-1',
    applicationName: 'Antigravity',
    currentVersion: '1.1.0',
    latestVersion: '1.2.0',
    downloadUrl: 'https://example.com/Antigravity-1.2.0.exe',
    expectedSha256: 'a'.repeat(64),
    installerKind: 'nsis' as const,
    commandPreview: ['C:\\staging\\app.exe', '/S'],
    blockers: [],
    canInstall: true,
  };

  const job = {
    id: 'job-1',
    installationId: 'inst-1',
    state: 'verifying',
    createdAt: 1,
    signatureStatus: 'verified',
    actualSha256: 'a'.repeat(64),
    commandPreview: preview.commandPreview,
  };

  it('loads scan config so startup can run automatic inventory', async () => {
    const scanConfig = {
      quickOnStartup: true,
      deepSchedule: 'manual',
      maxConcurrency: 4,
      exclusions: [],
      targets: [],
    };
    mockInvoke((command) => {
      if (command === 'system_health') return { ok: true };
      if (command === 'inventory_list') return [];
      if (command === 'scanner_sessions') return [];
      if (command === 'scanner_get_targets') return [];
      if (command === 'scanner_get_scan_config') return scanConfig;
      if (command === 'catalog_repositories') return [];
      if (command === 'update_history') return [];
      if (command === 'storage_get_roots') return null;
      if (command === 'analytics_usage_stats') return null;
      if (command === 'provider_list') return [];
      if (command === 'provider_get_config') return null;
      if (command === 'adoption_list') return [];
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    await store.refresh();

    expect(invokeMock).toHaveBeenCalledWith('scanner_get_scan_config', {});
    expect(store.scanConfig?.quickOnStartup).toBe(true);
  });

  it('previews the exact command without executing or downloading', async () => {
    mockInvoke((command) => {
      if (command === 'update_preview') return preview;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const result = await store.previewUpdate('inst-1', 'nsis');

    expect(invokeMock).toHaveBeenCalledWith('update_preview', {
      installationId: 'inst-1',
      installerKind: 'nsis',
    });
    expect(result?.commandPreview).toEqual(['C:\\staging\\app.exe', '/S']);
    expect(store.updatePreviews['inst-1']).toEqual(preview);
  });

  it('refuses prepare and execute without explicit consent before IPC', async () => {
    const store = useAppStore();

    expect(
      await store.prepareUpdate({
        installationId: 'inst-1',
        consent: false,
        installerKind: 'nsis',
      }),
    ).toBeNull();
    expect(await store.executeUpdate({ jobId: 'job-1', consent: false })).toBeNull();

    expect(store.error?.code).toBe('E-ADP-004');
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('forwards consent to prepare and caches the verified job', async () => {
    mockInvoke((command) => {
      if (command === 'update_prepare') return job;
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();

    const result = await store.prepareUpdate({
      installationId: 'inst-1',
      consent: true,
      installerKind: 'nsis',
    });

    expect(invokeMock).toHaveBeenCalledWith('update_prepare', {
      request: {
        installationId: 'inst-1',
        consent: true,
        installerKind: 'nsis',
        expectedSha256: undefined,
      },
    });
    expect(result?.state).toBe('verifying');
    expect(store.activeUpdateJob).toEqual(job);
    expect(store.updateHistory[0]).toEqual(job);
  });

  it('requires a second consent for execute and refreshes the job state', async () => {
    mockInvoke((command) => {
      if (command === 'update_execute') return { ...job, state: 'completed' };
      if (command === 'update_cancel') return { ...job, state: 'cancelled' };
      throw new Error(`unexpected command: ${command}`);
    });
    const store = useAppStore();
    store.activeUpdateJob = job;

    const executed = await store.executeUpdate({ jobId: 'job-1', consent: true });
    expect(invokeMock).toHaveBeenCalledWith('update_execute', {
      request: { jobId: 'job-1', consent: true },
    });
    expect(executed?.state).toBe('completed');

    const cancelled = await store.cancelUpdate('job-1');
    expect(invokeMock).toHaveBeenCalledWith('update_cancel', { jobId: 'job-1' });
    expect(cancelled).toBe(true);
    expect(store.activeUpdateJob?.state).toBe('cancelled');
  });
});
