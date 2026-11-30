import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { call, type AppErrorDto } from '@/lib/ipc';
import type {
  AdoptRequestDTO,
  AdoptionPreviewDTO,
  AdoptionRecordDTO,
  CapabilityCheckDTO,
  CliRunDTO,
  FindingDTO,
  HealthDTO,
  InstallationDTO,
  MappingSuggestionDTO,
  ProcessRequestDTO,
  ProviderCapability,
  ProviderConfigDTO,
  ProviderDescriptorDTO,
  ProviderGrantRequestDTO,
  ProviderStrategyDTO,
  RepositoryDTO,
  ScanConfigDTO,
  ScanMappingRequestDTO,
  ScanProgressDTO,
  ScanReportDTO,
  ScanSessionDTO,
  StartScanRequestDTO,
  StorageProfileDTO,
  StorageRootsDTO,
  InstallerKindDTO,
  UpdateExecuteRequestDTO,
  UpdateJobDTO,
  UpdatePrepareRequestDTO,
  UpdatePreviewDTO,
  UsageStatsDTO,
  VersionCheckDTO,
  WebUrlMappingDTO,
} from '@/lib/types';

export const useAppStore = defineStore('app', () => {
  const health = ref<HealthDTO | null>(null);
  const installations = ref<InstallationDTO[]>([]);
  const sessions = ref<ScanSessionDTO[]>([]);
  const repositories = ref<RepositoryDTO[]>([]);
  const updateHistory = ref<UpdateJobDTO[]>([]);
  const roots = ref<StorageRootsDTO | null>(null);
  const usage = ref<UsageStatsDTO | null>(null);
  const findings = ref<FindingDTO[]>([]);
  const scanTargets = ref<string[]>([]);
  const scanConfig = ref<ScanConfigDTO | null>(null);
  const mappingSuggestions = ref<Record<string, MappingSuggestionDTO[]>>({});
  const mappingSuggestionState = ref<Record<string, 'loading' | 'ready' | 'error'>>({});
  const storageProfiles = ref<Record<string, StorageProfileDTO>>({});
  const report = ref<ScanReportDTO | null>(null);
  const progress = ref<ScanProgressDTO | null>(null);
  const activeSessionId = ref<string | null>(null);
  const scanBusy = ref(false);
  const isLoading = ref(false);
  const error = ref<AppErrorDto | null>(null);

  // M3
  const providers = ref<ProviderDescriptorDTO[]>([]);
  const providerConfig = ref<ProviderConfigDTO | null>(null);
  const adoptionPreviews = ref<Record<string, AdoptionPreviewDTO>>({});
  const adoptions = ref<AdoptionRecordDTO[]>([]);
  const versionChecks = ref<Record<string, VersionCheckDTO>>({});
  const updatePreviews = ref<Record<string, UpdatePreviewDTO>>({});
  const activeUpdateJob = ref<UpdateJobDTO | null>(null);
  const updateBusy = ref(false);
  const cliBusy = ref(false);

  const installationCount = computed(() => installations.value.length);
  const isHealthy = computed(() => health.value?.ok === true);

  function activeAdoption(installationId: string): AdoptionRecordDTO | null {
    return (
      adoptions.value.find(
        (record) => record.installationId === installationId && record.state === 'active',
      ) ?? null
    );
  }

  async function refreshSessions(): Promise<void> {
    const result = await call<ScanSessionDTO[]>('scanner_sessions');
    if (result.ok) sessions.value = result.data;
    else error.value = result.error;
  }

  async function refreshInventory(): Promise<void> {
    const result = await call<InstallationDTO[]>('inventory_list');
    if (result.ok) installations.value = result.data;
    else error.value = result.error;
  }

  async function refreshProviders(): Promise<void> {
    const [providerResult, configResult] = await Promise.all([
      call<ProviderDescriptorDTO[]>('provider_list'),
      call<ProviderConfigDTO>('provider_get_config'),
    ]);
    if (providerResult.ok) providers.value = providerResult.data;
    else error.value = providerResult.error;
    if (configResult.ok) providerConfig.value = configResult.data;
    else error.value = configResult.error;
  }

  async function refreshAdoptions(): Promise<void> {
    const result = await call<AdoptionRecordDTO[]>('adoption_list');
    if (result.ok) adoptions.value = result.data;
    else error.value = result.error;
  }

  async function refresh(): Promise<void> {
    isLoading.value = true;
    error.value = null;

    const h = await call<HealthDTO>('system_health');
    if (h.ok) health.value = h.data;
    else error.value = h.error;

    await refreshInventory();
    await refreshSessions();

    const targets = await call<string[]>('scanner_get_targets');
    if (targets.ok) scanTargets.value = targets.data;
    else error.value = targets.error;

    const config = await call<ScanConfigDTO>('scanner_get_scan_config');
    if (config.ok) scanConfig.value = config.data;
    else error.value = config.error;

    const r = await call<RepositoryDTO[]>('catalog_repositories');
    if (r.ok) repositories.value = r.data;

    const u = await call<UpdateJobDTO[]>('update_history');
    if (u.ok) updateHistory.value = u.data;

    const st = await call<StorageRootsDTO>('storage_get_roots');
    if (st.ok) roots.value = st.data;

    const us = await call<UsageStatsDTO>('analytics_usage_stats');
    if (us.ok) usage.value = us.data;

    await refreshProviders();
    await refreshAdoptions();

    isLoading.value = false;
  }

  async function loadSession(sessionId: string): Promise<void> {
    activeSessionId.value = sessionId;
    progress.value = null;
    const [findingResult, reportResult] = await Promise.all([
      call<FindingDTO[]>('scanner_list_findings', { sessionId }),
      call<ScanReportDTO>('scanner_get_report', { sessionId }),
    ]);
    if (findingResult.ok) findings.value = findingResult.data;
    else error.value = findingResult.error;
    if (reportResult.ok) report.value = reportResult.data;
    else error.value = reportResult.error;
  }

  async function startScan(request: StartScanRequestDTO): Promise<boolean> {
    scanBusy.value = true;
    error.value = null;
    const result = await call<string>('scanner_start_scan', { request });
    if (!result.ok) {
      error.value = result.error;
      scanBusy.value = false;
      return false;
    }
    activeSessionId.value = result.data;
    findings.value = [];
    report.value = null;
    await refreshSessions();
    return true;
  }

  async function cancelScan(sessionId: string): Promise<void> {
    const result = await call<void>('scanner_cancel_scan', { sessionId });
    if (!result.ok) error.value = result.error;
  }

  async function resumeScan(sessionId: string): Promise<boolean> {
    scanBusy.value = true;
    const result = await call<void>('scanner_resume_scan', { sessionId });
    if (!result.ok) {
      error.value = result.error;
      scanBusy.value = false;
      return false;
    }
    await refreshSessions();
    return true;
  }

  async function setMapping(request: ScanMappingRequestDTO): Promise<boolean> {
    const result = await call<void>('scanner_set_mapping', { request });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    if (activeSessionId.value) await loadSession(activeSessionId.value);
    return true;
  }

  async function saveScanTargets(targets: string[]): Promise<boolean> {
    const result = await call<string[]>('scanner_set_targets', { targets });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    scanTargets.value = result.data;
    return true;
  }

  async function suggestMapping(findingId: string): Promise<MappingSuggestionDTO[]> {
    mappingSuggestionState.value[findingId] = 'loading';
    const result = await call<MappingSuggestionDTO[]>('scanner_suggest_mapping', { findingId });
    if (!result.ok) {
      error.value = result.error;
      mappingSuggestionState.value[findingId] = 'error';
      return [];
    }
    mappingSuggestions.value[findingId] = result.data;
    mappingSuggestionState.value[findingId] = 'ready';
    return result.data;
  }

  async function applySuggestion(
    findingId: string,
    suggestion: MappingSuggestionDTO,
  ): Promise<boolean> {
    if (!suggestion.installationId && !suggestion.applicationId) {
      error.value = {
        code: 'E-VAL-001',
        message: 'Gợi ý này chỉ để tham khảo; chưa có application/installation trong DB để gán.',
        retryable: false,
      };
      return false;
    }
    return setMapping({
      findingId,
      applicationId: suggestion.applicationId,
      installationId: suggestion.installationId,
    });
  }

  async function loadStorageProfile(name: string): Promise<StorageProfileDTO | null> {
    const result = await call<StorageProfileDTO | null>('catalog_storage_profile', { name });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    if (result.data) storageProfiles.value[name] = result.data;
    return result.data;
  }

  async function saveRoots(next: StorageRootsDTO): Promise<boolean> {
    const result = await call<void>('storage_set_roots', { roots: next });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    roots.value = next;
    return true;
  }

  async function setTracking(enabled: boolean): Promise<void> {
    const result = await call<void>('analytics_set_tracking', { enabled });
    if (!result.ok) {
      error.value = result.error;
      return;
    }
    if (usage.value) usage.value.trackingEnabled = enabled;
  }

  async function setProviderGrant(
    providerId: string,
    capability: ProviderCapability,
    allowed: boolean,
  ): Promise<boolean> {
    const request: ProviderGrantRequestDTO = { providerId, capability, allowed };
    const result = await call<void>('provider_set_grant', { request });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    const provider = providers.value.find((item) => item.id === providerId);
    if (provider) {
      provider.grantedCapabilities = allowed
        ? Array.from(new Set([...provider.grantedCapabilities, capability]))
        : provider.grantedCapabilities.filter((item) => item !== capability);
    }
    return true;
  }

  async function revokeProviderGrants(providerId: string): Promise<boolean> {
    const result = await call<void>('provider_revoke_grants', { providerId });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    const provider = providers.value.find((item) => item.id === providerId);
    if (provider) provider.grantedCapabilities = [];
    return true;
  }

  /** URL do user cung cấp cho app portable: lưu local, chỉ đọc khi bấm Kiểm tra trên web. */
  async function saveWebUrls(mappings: WebUrlMappingDTO[]): Promise<boolean> {
    const result = await call<WebUrlMappingDTO[]>('provider_set_web_urls', { mappings });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    if (providerConfig.value) providerConfig.value.webUrls = result.data;
    return true;
  }

  async function checkCapability(
    providerId: string,
    capability: ProviderCapability,
  ): Promise<CapabilityCheckDTO | null> {
    const result = await call<CapabilityCheckDTO>('provider_check_capability', {
      providerId,
      capability,
    });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    return result.data;
  }

  async function providerStrategies(
    installationId: string,
    capability: ProviderCapability,
  ): Promise<ProviderStrategyDTO[]> {
    const result = await call<ProviderStrategyDTO[]>('provider_strategies', {
      installationId,
      capability,
    });
    if (!result.ok) {
      error.value = result.error;
      return [];
    }
    return result.data;
  }

  async function validateManifest(manifest: Record<string, unknown>): Promise<boolean> {
    const result = await call<void>('provider_validate_manifest', { manifest });
    if (!result.ok) error.value = result.error;
    return result.ok;
  }

  async function runCli(
    request: ProcessRequestDTO,
    elevationConfirmed = false,
  ): Promise<CliRunDTO | null> {
    cliBusy.value = true;
    const result = await call<CliRunDTO>('provider_run_cli', { request, elevationConfirmed });
    cliBusy.value = false;
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    return result.data;
  }

  async function cancelCli(operationId: string): Promise<boolean> {
    const result = await call<void>('provider_cancel_cli', { operationId });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    return true;
  }

  async function previewAdoption(installationId: string): Promise<AdoptionPreviewDTO | null> {
    const result = await call<AdoptionPreviewDTO>('adoption_preview', { installationId });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    adoptionPreviews.value[installationId] = result.data;
    return result.data;
  }

  async function adoptInstallation(
    installationId: string,
    capabilities: ProviderCapability[],
    consent: boolean,
  ): Promise<AdoptionRecordDTO | null> {
    // Defense in depth: backend cũng từ chối E-ADP-004 nếu UI gửi sai.
    if (!consent) {
      error.value = {
        code: 'E-ADP-004',
        message: 'Chưa có xác nhận người dùng.',
        retryable: false,
      };
      return null;
    }
    const request: AdoptRequestDTO = { installationId, capabilities, consent };
    const result = await call<AdoptionRecordDTO>('adoption_adopt', { request });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    adoptions.value = [
      result.data,
      ...adoptions.value.filter((item) => item.installationId !== result.data.installationId),
    ];
    await refreshInventory();
    return result.data;
  }

  async function revokeAdoption(recordId: string): Promise<boolean> {
    const result = await call<void>('adoption_revoke', { recordId });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    adoptions.value = adoptions.value.filter((item) => item.id !== recordId);
    await refreshInventory();
    return true;
  }

  async function checkVersion(installationId: string): Promise<VersionCheckDTO | null> {
    const result = await call<VersionCheckDTO>('version_check', { installationId });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    versionChecks.value[installationId] = result.data;
    return result.data;
  }

  /** Gọi network một cách tường minh theo ý user; kết quả được cache lại ở backend. */
  async function checkVersionWeb(installationId: string): Promise<VersionCheckDTO | null> {
    const result = await call<VersionCheckDTO>('version_check_web', { installationId });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    versionChecks.value[installationId] = result.data;
    return result.data;
  }

  /** Bước 1 của pipeline: chỉ đọc cache local, không network, không thực thi. */
  async function previewUpdate(
    installationId: string,
    installerKind: InstallerKindDTO,
  ): Promise<UpdatePreviewDTO | null> {
    const result = await call<UpdatePreviewDTO>('update_preview', {
      installationId,
      installerKind,
    });
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    updatePreviews.value[installationId] = result.data;
    return result.data;
  }

  function requireConsent(consent: boolean): boolean {
    if (consent) return true;
    // Defense in depth: backend cũng trả E-ADP-004 nếu UI gửi sai.
    error.value = {
      code: 'E-ADP-004',
      message: 'Chưa có xác nhận người dùng cho hành động này.',
      retryable: false,
    };
    return false;
  }

  function rememberJob(job: UpdateJobDTO): void {
    activeUpdateJob.value = job;
    updateHistory.value = [job, ...updateHistory.value.filter((item) => item.id !== job.id)];
  }

  /** Bước 2: tải + verify. Bắt buộc consent=true trong request. */
  async function prepareUpdate(request: UpdatePrepareRequestDTO): Promise<UpdateJobDTO | null> {
    if (!requireConsent(request.consent)) return null;
    updateBusy.value = true;
    const result = await call<UpdateJobDTO>('update_prepare', { request });
    updateBusy.value = false;
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    rememberJob(result.data);
    return result.data;
  }

  /** Bước 3→4: hỏi lại consent, kiểm tra lại grant, rồi chạy silent installer. */
  async function executeUpdate(request: UpdateExecuteRequestDTO): Promise<UpdateJobDTO | null> {
    if (!requireConsent(request.consent)) return null;
    updateBusy.value = true;
    const result = await call<UpdateJobDTO>('update_execute', { request });
    updateBusy.value = false;
    if (!result.ok) {
      error.value = result.error;
      return null;
    }
    rememberJob(result.data);
    return result.data;
  }

  async function cancelUpdate(jobId: string): Promise<boolean> {
    const result = await call<UpdateJobDTO>('update_cancel', { jobId });
    if (!result.ok) {
      error.value = result.error;
      return false;
    }
    rememberJob(result.data);
    return true;
  }

  let eventCleanup: Array<() => void> = [];
  async function initScanEvents(): Promise<void> {
    if (eventCleanup.length > 0) return;
    try {
      const { listen } = await import('@tauri-apps/api/event');
      eventCleanup.push(
        await listen<ScanProgressDTO>('scan://progress', (event) => {
          progress.value = event.payload;
          activeSessionId.value = event.payload.sessionId;
        }),
        await listen<{ sessionId: string }>('scan://completed', async (event) => {
          scanBusy.value = false;
          await refreshSessions();
          await refreshInventory();
          await loadSession(event.payload.sessionId);
        }),
        await listen<{ sessionId: string }>('scan://cancelled', async (event) => {
          scanBusy.value = false;
          await refreshSessions();
          await loadSession(event.payload.sessionId);
        }),
        await listen<{ sessionId: string; error: AppErrorDto }>('scan://failed', async (event) => {
          scanBusy.value = false;
          error.value = event.payload.error;
          await refreshSessions();
        }),
        await listen<{ providerId: string; code: string; operation: string }>(
          'provider://error',
          (event) => {
            error.value = {
              code: event.payload.code,
              message: `Provider ${event.payload.providerId}: ${event.payload.operation} thất bại.`,
              retryable: false,
            };
          },
        ),
      );
    } catch {
      // Browser-only dev mode: IPC events không tồn tại, các action vẫn trả error envelope.
    }
  }

  return {
    health,
    installations,
    sessions,
    repositories,
    updateHistory,
    roots,
    usage,
    findings,
    scanTargets,
    scanConfig,
    mappingSuggestions,
    mappingSuggestionState,
    storageProfiles,
    report,
    progress,
    activeSessionId,
    scanBusy,
    isLoading,
    error,
    installationCount,
    isHealthy,
    providers,
    providerConfig,
    adoptionPreviews,
    adoptions,
    versionChecks,
    updatePreviews,
    activeUpdateJob,
    updateBusy,
    cliBusy,
    activeAdoption,
    refresh,
    refreshSessions,
    refreshInventory,
    refreshProviders,
    refreshAdoptions,
    loadSession,
    startScan,
    cancelScan,
    resumeScan,
    setMapping,
    saveScanTargets,
    suggestMapping,
    applySuggestion,
    loadStorageProfile,
    saveRoots,
    setTracking,
    setProviderGrant,
    revokeProviderGrants,
    saveWebUrls,
    checkCapability,
    providerStrategies,
    validateManifest,
    runCli,
    cancelCli,
    previewAdoption,
    adoptInstallation,
    revokeAdoption,
    checkVersion,
    checkVersionWeb,
    previewUpdate,
    prepareUpdate,
    executeUpdate,
    cancelUpdate,
    initScanEvents,
  };
});
