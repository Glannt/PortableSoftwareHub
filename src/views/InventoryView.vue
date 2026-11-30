<script setup lang="ts">
import { computed, ref } from 'vue';
import { CheckCircle2, Globe, RotateCcw, SearchCheck, ShieldCheck } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import {
  categoryLabel,
  currentVersionLabel,
  installTypeLabel,
  latestSourceLabel,
  latestVersionLabel,
  versionConfidenceLabel,
} from '@/lib/display';
import {
  CAPABILITY_LABELS,
  CONSENT_CAPABILITIES,
  type ProviderCapability,
  type ProviderStrategyDTO,
} from '@/lib/types';
import Card from '@/components/ui/Card.vue';
import Badge from '@/components/ui/Badge.vue';
import Button from '@/components/ui/Button.vue';

const store = useAppStore();
const expandedId = ref<string | null>(null);
const selectedCapabilities = ref<ProviderCapability[]>([]);
const consent = ref(false);
const strategies = ref<ProviderStrategyDTO[]>([]);

const preview = computed(() =>
  expandedId.value ? store.adoptionPreviews[expandedId.value] ?? null : null,
);
const versionCheck = computed(() =>
  expandedId.value ? store.versionChecks[expandedId.value] ?? null : null,
);
const activeInstallation = computed(() =>
  expandedId.value
    ? store.installations.find((item) => item.id === expandedId.value) ?? null
    : null,
);
const activeRecord = computed(() =>
  expandedId.value ? store.activeAdoption(expandedId.value) : null,
);
const consentOptions = computed(() =>
  (preview.value?.availableCapabilities ?? []).filter((cap) =>
    CONSENT_CAPABILITIES.includes(cap),
  ),
);
const canAdopt = computed(
  () => !!preview.value && consent.value && selectedCapabilities.value.length > 0,
);

const statusVariant = (status: string): 'default' | 'secondary' | 'warning' | 'danger' => {
  if (status === 'managed') return 'default';
  if (status === 'pending_adoption') return 'warning';
  if (status === 'unmanaged') return 'danger';
  return 'secondary';
};

const versionVariant = (state: string): 'default' | 'secondary' | 'warning' => {
  if (state === 'update_available') return 'warning';
  if (state === 'up_to_date') return 'default';
  return 'secondary';
};

async function select(id: string): Promise<void> {
  if (expandedId.value === id) {
    expandedId.value = null;
    return;
  }
  expandedId.value = id;
  selectedCapabilities.value = [];
  consent.value = false;
  strategies.value = [];
  await Promise.all([store.previewAdoption(id), store.providerStrategies(id, 'update')]);
}

function toggleCapability(cap: ProviderCapability, checked: boolean): void {
  selectedCapabilities.value = checked
    ? Array.from(new Set([...selectedCapabilities.value, cap]))
    : selectedCapabilities.value.filter((item) => item !== cap);
}

async function adopt(): Promise<void> {
  if (!expandedId.value || !canAdopt.value) return;
  const result = await store.adoptInstallation(
    expandedId.value,
    selectedCapabilities.value,
    consent.value,
  );
  if (!result) return;
  selectedCapabilities.value = [];
  consent.value = false;
  expandedId.value = null;
  await store.refreshAdoptions();
}

async function revoke(): Promise<void> {
  if (!activeRecord.value) return;
  const ok = await store.revokeAdoption(activeRecord.value.id);
  if (ok) await store.refreshAdoptions();
}

async function checkVersion(): Promise<void> {
  if (expandedId.value) await store.checkVersion(expandedId.value);
}

async function checkVersionWeb(): Promise<void> {
  if (expandedId.value) await store.checkVersionWeb(expandedId.value);
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Inventory</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Một application có thể có nhiều installation; inventory được populate bởi Scanner.
        Adopt chỉ ghi nhận sau khi bạn xác nhận từng capability.
      </p>
    </div>

    <Card :padded="false">
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead class="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
            <tr>
              <th scope="col" class="px-5 py-3">Application / nhóm</th>
              <th scope="col" class="px-5 py-3">Folder app</th>
              <th scope="col" class="px-5 py-3">Version trên máy</th>
              <th scope="col" class="px-5 py-3">Loại cài đặt</th>
              <th scope="col" class="px-5 py-3">Management</th>
              <th scope="col" class="px-5 py-3">Update</th>
              <th scope="col" class="px-5 py-3">Actions</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in store.installations"
              :key="item.id"
              class="border-b border-border/60 last:border-0"
            >
              <td class="px-5 py-3 font-medium">
                {{ item.applicationName }}
                <span class="mt-0.5 block text-[10px] font-normal text-muted-foreground">
                  Nhóm: {{ categoryLabel(item.category) }}
                </span>
              </td>
              <td
                class="max-w-xs truncate px-5 py-3 font-mono text-xs text-muted-foreground"
                :title="item.installPath"
              >
                {{ item.installPath }}
              </td>
              <td class="px-5 py-3 font-mono text-xs">
                {{ currentVersionLabel(item) }}
                <span class="block text-[10px] text-muted-foreground">
                  Tin cậy: {{ versionConfidenceLabel(item) }}
                </span>
              </td>
              <td class="px-5 py-3">
                <Badge variant="secondary">{{ installTypeLabel(item) }}</Badge>
                <span
                  v-if="item.executablePath"
                  class="mt-1 block max-w-[14rem] truncate font-mono text-[10px] text-muted-foreground"
                  :title="item.executablePath"
                >
                  {{ item.executablePath }}
                </span>
              </td>
              <td class="px-5 py-3">
                <Badge :variant="statusVariant(item.managementStatus)">
                  {{ item.managementStatus }}
                </Badge>
              </td>
              <td class="px-5 py-3 text-xs text-muted-foreground">{{ item.updateCapability }}</td>
              <td class="px-5 py-3">
                <Button
                  variant="outline"
                  size="sm"
                  :aria-expanded="expandedId === item.id"
                  @click="select(item.id)"
                >
                  {{ expandedId === item.id ? 'Đóng' : 'Chi tiết' }}
                </Button>
              </td>
            </tr>
            <tr v-if="store.installations.length === 0">
              <td colspan="7" class="px-5 py-10 text-center text-sm text-muted-foreground">
                Chưa có installation. Inventory registry/AppX chạy tự động lúc mở app; dùng tab Scanner để nhận diện app portable.
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </Card>

    <Card v-if="expandedId && preview">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h3 class="font-semibold">Adopt · {{ preview.applicationName }}</h3>
          <p class="mt-1 font-mono text-xs text-muted-foreground">{{ preview.installPath }}</p>
        </div>
        <Badge :variant="preview.identityConfidence === 'high' ? 'default' : 'warning'">
          identity: {{ preview.identityConfidence }}
        </Badge>
      </div>

      <dl class="mt-4 grid gap-3 text-sm sm:grid-cols-2">
        <div>
          <dt class="text-xs uppercase tracking-wide text-muted-foreground">Provider</dt>
          <dd class="mt-0.5">{{ preview.providerId ?? 'Không xác định' }}</dd>
        </div>
        <div>
          <dt class="text-xs uppercase tracking-wide text-muted-foreground">Package</dt>
          <dd class="mt-0.5 font-mono text-xs">{{ preview.packageId ?? '—' }}</dd>
        </div>
        <div>
          <dt class="text-xs uppercase tracking-wide text-muted-foreground">Updater hiện có</dt>
          <dd class="mt-0.5">{{ preview.detectedUpdater ?? 'Không phát hiện' }}</dd>
        </div>
        <div>
          <dt class="text-xs uppercase tracking-wide text-muted-foreground">Instances</dt>
          <dd class="mt-0.5">{{ preview.instances.length }}</dd>
        </div>
      </dl>

      <div class="mt-5 border-t border-border pt-4">
        <h4 class="text-sm font-medium">Capability sẽ cấp cho Hub</h4>
        <p class="mt-1 text-xs text-muted-foreground">
          Chỉ chọn capability bạn muốn Hub thực hiện. Hub không di chuyển, gỡ cài đặt hay thay
          updater của ứng dụng bên ngoài.
        </p>
        <div v-if="consentOptions.length === 0" class="mt-3 text-sm text-muted-foreground">
          Provider này chưa được grant đủ capability side-effect. Vào Settings để cấp grant trước.
        </div>
        <div v-else class="mt-3 grid gap-2 sm:grid-cols-2">
          <label
            v-for="cap in consentOptions"
            :key="cap"
            class="flex items-center gap-2 rounded-md border border-border px-3 py-2 text-sm"
          >
            <input
              type="checkbox"
              class="h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
              :checked="selectedCapabilities.includes(cap)"
              @change="toggleCapability(cap, ($event.target as HTMLInputElement).checked)"
            />
            <span>{{ CAPABILITY_LABELS[cap] }}</span>
          </label>
        </div>
      </div>

      <div class="mt-5 border-t border-border pt-4">
        <label class="flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            class="mt-1 h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
            :checked="consent"
            @change="consent = ($event.target as HTMLInputElement).checked"
          />
          <span>
            Tôi xác nhận cho Hub quản lý các capability đã chọn.
            <span class="block text-xs text-muted-foreground">
              Đây là consent riêng cho installation này; không áp dụng cho ứng dụng khác.
            </span>
          </span>
        </label>

        <ul class="mt-4 space-y-1 text-xs text-muted-foreground">
          <li v-for="warning in preview.warnings" :key="warning">• {{ warning }}</li>
        </ul>

        <div class="mt-4 flex flex-wrap items-center gap-3">
          <Button :disabled="!canAdopt" @click="adopt">
            <ShieldCheck class="h-4 w-4" aria-hidden="true" /> Adopt
          </Button>
          <Button
            v-if="activeRecord"
            variant="outline"
            @click="revoke"
          >
            <RotateCcw class="h-4 w-4" aria-hidden="true" /> Revoke
          </Button>
          <span v-if="activeRecord" class="text-xs text-primary" role="status">
            Managed · {{ activeRecord.grantedCapabilities.map((c) => CAPABILITY_LABELS[c]).join(', ') }}
          </span>
        </div>
      </div>
    </Card>

    <Card v-if="expandedId && preview">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 class="font-semibold">Version check</h3>
          <p class="mt-1 text-xs text-muted-foreground">
            Hiện rõ version trên máy, loại cài đặt và nguồn của version mới nhất. Không tự cập nhật.
          </p>
        </div>
        <div class="flex gap-2">
          <Button variant="outline" size="sm" @click="checkVersion">
            <SearchCheck class="h-4 w-4" aria-hidden="true" /> Kiểm tra cache
          </Button>
          <Button variant="outline" size="sm" @click="checkVersionWeb">
            <Globe class="h-4 w-4" aria-hidden="true" /> Kiểm tra trên web
          </Button>
        </div>
      </div>

      <div v-if="versionCheck" class="mt-4 space-y-3 text-sm">
        <dl class="grid gap-2 rounded-md border border-border p-3 text-xs">
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Version hiện tại trên máy</dt>
            <dd class="font-mono">{{ versionCheck.currentVersion?.trim() || 'Chưa xác định' }}</dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Folder app / nhóm</dt>
            <dd class="max-w-[20rem] truncate font-mono" :title="activeInstallation?.installPath">
              {{ activeInstallation?.installPath ?? '—' }}
              <span class="ml-1 font-sans text-muted-foreground">
                ({{ categoryLabel(activeInstallation?.category) }})
              </span>
            </dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Loại cài đặt</dt>
            <dd>{{ activeInstallation ? installTypeLabel(activeInstallation) : 'Không rõ' }}</dd>
          </div>
          <div v-if="activeInstallation?.executablePath" class="flex justify-between gap-4">
            <dt class="text-muted-foreground">EXE trên máy</dt>
            <dd class="max-w-[20rem] truncate font-mono" :title="activeInstallation.executablePath">
              {{ activeInstallation.executablePath }}
            </dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Version mới nhất</dt>
            <dd class="font-mono">
              {{ latestVersionLabel(versionCheck.latestVersion, versionCheck.latestSource) }}
            </dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Nguồn version mới nhất</dt>
            <dd>{{ latestSourceLabel(versionCheck.latestSource) }}</dd>
          </div>
        </dl>
        <div class="flex items-center gap-2">
          <Badge :variant="versionVariant(versionCheck.state)">{{ versionCheck.state }}</Badge>
          <span class="text-xs text-muted-foreground">
            {{ activeInstallation ? versionConfidenceLabel(activeInstallation) : '' }}
          </span>
        </div>
        <p class="text-xs text-muted-foreground">{{ versionCheck.reason }}</p>
        <p v-if="versionCheck.changelog" class="whitespace-pre-wrap text-xs">
          {{ versionCheck.changelog }}
        </p>
        <p v-if="versionCheck.strategyIds.length === 0" class="text-xs text-muted-foreground">
          Không có strategy khả dụng — hiển thị Manual/Unsupported, không hiện nút Update.
        </p>
      </div>

      <div v-if="strategies.length > 0" class="mt-5 border-t border-border pt-4">
        <h4 class="text-sm font-medium">Provider strategy cho update</h4>
        <ul class="mt-2 space-y-1 text-xs text-muted-foreground">
          <li v-for="strategy in strategies" :key="strategy.providerId">
            #{{ strategy.score }} · {{ strategy.providerName }} · {{ strategy.reason }}
          </li>
        </ul>
      </div>

      <p class="mt-4 flex items-center gap-2 text-xs text-muted-foreground">
        <CheckCircle2 class="h-4 w-4" aria-hidden="true" />
        Revoke chuyển Managed → Unmanaged nhưng giữ nguyên installation/application.
      </p>
    </Card>
  </div>
</template>
