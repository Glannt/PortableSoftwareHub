import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { call, type AppErrorDto } from '@/lib/ipc';
import type {
  HealthDTO,
  ProviderCapability,
  ProviderConfigDTO,
  ProviderDescriptorDTO,
  ProviderGrantRequestDTO,
  StorageRootsDTO,
  UsageStatsDTO,
} from '@/lib/types';

export const useAppStore = defineStore('app', () => {
  const health = ref<HealthDTO | null>(null);
  const roots = ref<StorageRootsDTO | null>(null);
  const usage = ref<UsageStatsDTO | null>(null);
  const isLoading = ref(false);
  const error = ref<AppErrorDto | null>(null);
  const providers = ref<ProviderDescriptorDTO[]>([]);
  const providerConfig = ref<ProviderConfigDTO | null>(null);

  const isHealthy = computed(() => health.value?.ok === true);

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

  async function refresh(): Promise<void> {
    isLoading.value = true;
    error.value = null;

    const h = await call<HealthDTO>('system_health');
    if (h.ok) health.value = h.data;
    else error.value = h.error;

    const st = await call<StorageRootsDTO>('storage_get_roots');
    if (st.ok) roots.value = st.data;

    const us = await call<UsageStatsDTO>('analytics_usage_stats');
    if (us.ok) usage.value = us.data;

    await refreshProviders();

    isLoading.value = false;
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

  async function validateManifest(manifest: Record<string, unknown>): Promise<boolean> {
    const result = await call<void>('provider_validate_manifest', { manifest });
    if (!result.ok) error.value = result.error;
    return result.ok;
  }

  return {
    health,
    roots,
    usage,
    isLoading,
    error,
    isHealthy,
    providers,
    providerConfig,
    refresh,
    refreshProviders,
    saveRoots,
    setTracking,
    setProviderGrant,
    revokeProviderGrants,
    validateManifest,
  };
});
