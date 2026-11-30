<script setup lang="ts">
import { Compass } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import {
  CAPABILITY_LABELS,
  CONSENT_CAPABILITIES,
  type ProviderCapability,
  type ProviderDescriptorDTO,
} from '@/lib/types';
import Card from '@/components/ui/Card.vue';
import Badge from '@/components/ui/Badge.vue';

const store = useAppStore();

function capabilityEntries(
  provider: ProviderDescriptorDTO,
): Array<{ capability: ProviderCapability; granted: boolean }> {
  return (Object.keys(provider.capabilities) as ProviderCapability[])
    .filter((capability) => provider.capabilities[capability])
    .map((capability) => ({
      capability,
      granted:
        !CONSENT_CAPABILITIES.includes(capability) ||
        provider.grantedCapabilities.includes(capability),
    }));
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Discover</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Catalog nhiều nguồn: GitHub · WinGet · Scoop · custom repository. Provider chỉ khai báo
        capability; action có side-effect cần grant riêng trong Settings.
      </p>
    </div>

    <Card>
      <div class="mb-4 flex items-center justify-between">
        <h3 class="font-semibold">Providers</h3>
        <Badge variant="secondary">{{ store.providers.length }}</Badge>
      </div>
      <ul v-if="store.providers.length > 0" class="space-y-3 text-sm">
        <li
          v-for="provider in store.providers"
          :key="provider.id"
          class="rounded-md border border-border p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <p class="font-medium">{{ provider.displayName }}</p>
              <p class="font-mono text-xs text-muted-foreground">
                {{ provider.id }} · adapter v{{ provider.adapterVersion }}
              </p>
            </div>
            <div class="flex items-center gap-2">
              <Badge :variant="provider.trustLevel === 'official' ? 'default' : 'secondary'">
                {{ provider.trustLevel }}
              </Badge>
              <a
                v-if="provider.homepageUrl"
                :href="provider.homepageUrl"
                target="_blank"
                rel="noreferrer"
                class="text-xs text-primary underline underline-offset-2"
              >
                Homepage
              </a>
            </div>
          </div>
          <div class="mt-3 flex flex-wrap gap-1.5">
            <Badge
              v-for="entry in capabilityEntries(provider)"
              :key="entry.capability"
              :variant="entry.granted ? 'outline' : 'warning'"
            >
              {{ CAPABILITY_LABELS[entry.capability] }}{{ entry.granted ? '' : ' · cần grant' }}
            </Badge>
          </div>
        </li>
      </ul>
      <div v-else class="grid place-items-center py-12 text-center">
        <Compass class="mb-3 h-8 w-8 text-muted-foreground" aria-hidden="true" />
        <p class="text-sm text-muted-foreground">Chưa có provider khả dụng.</p>
      </div>
    </Card>

    <Card>
      <div class="mb-4 flex items-center justify-between">
        <h3 class="font-semibold">Repositories</h3>
        <Badge variant="secondary">{{ store.repositories.length }}</Badge>
      </div>
      <div v-if="store.repositories.length === 0" class="grid place-items-center py-12 text-center">
        <Compass class="mb-3 h-8 w-8 text-muted-foreground" aria-hidden="true" />
        <p class="text-sm text-muted-foreground">Chưa có repository được cấu hình.</p>
      </div>
      <ul v-else class="space-y-2 text-sm">
        <li
          v-for="repo in store.repositories"
          :key="repo.id"
          class="flex items-center justify-between rounded-md border border-border px-3 py-2"
        >
          <div>
            <p class="font-medium">{{ repo.name }}</p>
            <p class="font-mono text-xs text-muted-foreground">{{ repo.url }}</p>
          </div>
          <Badge :variant="repo.trustLevel === 'official' ? 'default' : 'warning'">
            {{ repo.trustLevel }}
          </Badge>
        </li>
      </ul>
    </Card>
  </div>
</template>
