<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import { FileJson2, Save, ShieldCheck } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import {
  CAPABILITY_LABELS,
  CONSENT_CAPABILITIES,
  type ProviderCapability,
  type ProviderDescriptorDTO,
  type StorageRootsDTO,
  type TrustLevel,
  type WebUrlMappingDTO,
} from '@/lib/types';
import Card from '@/components/ui/Card.vue';
import Button from '@/components/ui/Button.vue';
import Badge from '@/components/ui/Badge.vue';

const store = useAppStore();
const form = reactive<StorageRootsDTO>({
  apps: '',
  downloads: '',
  cache: '',
  backups: '',
  repository: '',
  logs: '',
});
const saved = ref(false);
const grantMessage = ref('');
const manifestText = ref('');
const manifestState = ref<'idle' | 'valid' | 'invalid'>('idle');
const webUrls = ref<WebUrlMappingDTO[]>([]);
const webUrlApp = ref('');
const webUrlValue = ref('');
const webUrlMessage = ref('');

watch(
  () => store.roots,
  (roots) => {
    if (roots) Object.assign(form, roots);
  },
  { immediate: true },
);

const fields: Array<{ key: keyof StorageRootsDTO; label: string; hint: string }> = [
  { key: 'apps', label: 'Apps', hint: 'Ứng dụng do Hub quản lý' },
  { key: 'downloads', label: 'Downloads', hint: 'Staging + completed' },
  { key: 'cache', label: 'Cache', hint: 'Metadata provider, icons' },
  { key: 'backups', label: 'Backups', hint: 'Policy từng installation' },
  { key: 'repository', label: 'Repository', hint: 'Custom manifests' },
  { key: 'logs', label: 'Logs', hint: 'tracing output' },
];

const trustRank: Record<TrustLevel, number> = {
  untrusted: 0,
  community: 1,
  trusted: 2,
  official: 3,
};

const grantHint = computed(() => grantMessage.value);

function grantBlocked(provider: ProviderDescriptorDTO, cap: ProviderCapability): boolean {
  const minimum = cap === 'uninstall' ? 2 : 1;
  return trustRank[provider.trustLevel] < minimum;
}

function declaredCapabilities(provider: ProviderDescriptorDTO): ProviderCapability[] {
  return CONSENT_CAPABILITIES.filter((cap) => provider.capabilities[cap]);
}

async function toggleGrant(
  provider: ProviderDescriptorDTO,
  cap: ProviderCapability,
  allowed: boolean,
): Promise<void> {
  const ok = await store.setProviderGrant(provider.id, cap, allowed);
  grantMessage.value = ok
    ? `Đã ${allowed ? 'cấp' : 'thu hồi'} ${CAPABILITY_LABELS[cap]} cho ${provider.displayName}.`
    : `Không cập nhật được grant của ${provider.displayName}.`;
}

async function revokeAll(provider: ProviderDescriptorDTO): Promise<void> {
  const ok = await store.revokeProviderGrants(provider.id);
  grantMessage.value = ok
    ? `Đã thu hồi mọi grant của ${provider.displayName}.`
    : `Không thu hồi được grant của ${provider.displayName}.`;
}

async function save(): Promise<void> {
  saved.value = await store.saveRoots({ ...form });
}

watch(
  () => store.providerConfig,
  (config) => {
    if (config) webUrls.value = config.webUrls.map((item) => ({ ...item }));
  },
  { immediate: true },
);

function addWebUrl(): void {
  const appName = webUrlApp.value.trim();
  const url = webUrlValue.value.trim();
  if (!appName || !/^https?:\/\//i.test(url)) {
    webUrlMessage.value = 'Cần tên app và URL bắt đầu bằng http:// hoặc https://.';
    return;
  }
  webUrls.value = [
    ...webUrls.value.filter((item) => item.appName.toLowerCase() !== appName.toLowerCase()),
    { appName, url },
  ];
  webUrlApp.value = '';
  webUrlValue.value = '';
  webUrlMessage.value = '';
}

function removeWebUrl(appName: string): void {
  webUrls.value = webUrls.value.filter((item) => item.appName !== appName);
}

async function saveWebUrls(): Promise<void> {
  const ok = await store.saveWebUrls(webUrls.value);
  webUrlMessage.value = ok
    ? `Đã lưu ${webUrls.value.length} URL. Chỉ đọc khi bạn bấm "Kiểm tra trên web".`
    : 'Không lưu được URL. Kiểm tra lại định dạng.';
}

async function validateManifest(): Promise<void> {
  try {
    const parsed = JSON.parse(manifestText.value) as Record<string, unknown>;
    manifestState.value = (await store.validateManifest(parsed)) ? 'valid' : 'invalid';
  } catch {
    manifestState.value = 'invalid';
    store.error = {
      code: 'E-PROV-003',
      message: 'Manifest không phải JSON hợp lệ.',
      retryable: false,
    };
  }
}
</script>

<template>
  <div class="max-w-4xl space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Settings</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Storage roots, privacy preferences và provider grants được lưu local.
      </p>
    </div>

    <Card>
      <h3 class="mb-1 font-semibold">Storage roots</h3>
      <p class="mb-5 text-xs text-muted-foreground">Mọi đường dẫn được validate trước khi ghi cấu hình.</p>
      <form class="space-y-4" @submit.prevent="save">
        <div v-for="field in fields" :key="field.key" class="grid gap-2 sm:grid-cols-[140px_1fr] sm:items-center">
          <label :for="`root-${field.key}`" class="text-sm font-medium">
            {{ field.label }}
            <span class="block text-xs font-normal text-muted-foreground">{{ field.hint }}</span>
          </label>
          <input
            :id="`root-${field.key}`"
            v-model="form[field.key]"
            type="text"
            class="h-9 w-full rounded-md border border-input bg-background px-3 font-mono text-xs focus-visible:ring-2 focus-visible:ring-ring"
          />
        </div>

        <div class="flex items-center gap-3 border-t border-border pt-4">
          <Button type="submit" :disabled="store.isLoading"><Save class="h-4 w-4" aria-hidden="true" /> Lưu cấu hình</Button>
          <span v-if="saved" class="text-xs text-primary" role="status">Đã lưu.</span>
        </div>
      </form>
    </Card>

    <Card>
      <h3 class="mb-1 font-semibold">Privacy</h3>
      <label class="flex items-start gap-3 text-sm">
        <input
          type="checkbox"
          class="mt-1 h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
          :checked="store.usage?.trackingEnabled ?? false"
          @change="store.setTracking(($event.target as HTMLInputElement).checked)"
        />
        <span>
          Bật personal usage tracking
          <span class="block text-xs text-muted-foreground">
            Mặc định tắt (opt-in). Chỉ metadata tối thiểu, không gửi lên mạng; có thể xóa lịch sử.
          </span>
        </span>
      </label>
    </Card>

    <Card>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 class="font-semibold">Provider capability grants</h3>
          <p class="mt-1 text-xs text-muted-foreground">
            Capability đọc không cần grant. Capability có side-effect chỉ chạy sau khi bạn cấp
            riêng từng capability và provider đạt trust tối thiểu.
          </p>
        </div>
        <Badge variant="secondary">{{ store.providers.length }} providers</Badge>
      </div>

      <p v-if="grantHint" class="mt-3 text-xs text-primary" role="status">{{ grantHint }}</p>

      <div class="mt-4 space-y-3">
        <div
          v-for="provider in store.providers"
          :key="provider.id"
          class="rounded-md border border-border p-4"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <p class="text-sm font-medium">
                {{ provider.displayName }}
                <span class="ml-1 font-mono text-xs text-muted-foreground">{{ provider.code }}</span>
              </p>
              <p class="mt-0.5 text-xs text-muted-foreground">
                trust: {{ provider.trustLevel }} · adapter v{{ provider.adapterVersion }}
              </p>
            </div>
            <Button
              variant="ghost"
              size="sm"
              :disabled="provider.grantedCapabilities.length === 0"
              @click="revokeAll(provider)"
            >
              Thu hồi tất cả
            </Button>
          </div>

          <div v-if="declaredCapabilities(provider).length === 0" class="mt-3 text-xs text-muted-foreground">
            Provider này không khai báo capability có side-effect.
          </div>
          <div v-else class="mt-3 grid gap-2 sm:grid-cols-2">
            <label
              v-for="cap in declaredCapabilities(provider)"
              :key="cap"
              class="flex items-start gap-2 rounded-md border border-border px-3 py-2 text-sm"
            >
              <input
                type="checkbox"
                class="mt-1 h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
                :checked="provider.grantedCapabilities.includes(cap)"
                :disabled="grantBlocked(provider, cap)"
                @change="toggleGrant(provider, cap, ($event.target as HTMLInputElement).checked)"
              />
              <span>
                {{ CAPABILITY_LABELS[cap] }}
                <span v-if="grantBlocked(provider, cap)" class="block text-xs text-muted-foreground">
                  trust không đủ — capability bị chặn
                </span>
              </span>
            </label>
          </div>
        </div>
      </div>
    </Card>

    <Card>
      <h3 class="flex items-center gap-2 font-semibold">
        <ShieldCheck class="h-4 w-4" aria-hidden="true" /> CLI boundary
      </h3>
      <p class="mt-2 text-xs text-muted-foreground">
        Chỉ executable trong allowlist, truyền bằng <code>executable</code> + mảng
        <code>args</code>. Không có field shell/cmd/script/commandLine; timeout 1–600s, cancel hợp
        tác, stdout/stderr cap 1 MiB và mọi request bị từ chối đều ghi audit.
      </p>
      <div class="mt-3 flex flex-wrap gap-2">
        <Badge
          v-for="entry in store.providerConfig?.allowlist ?? []"
          :key="entry"
          variant="outline"
        >
          {{ entry }}
        </Badge>
      </div>
      <p class="mt-3 text-xs text-muted-foreground">
        file:// manifest: {{ store.providerConfig?.allowFileUrlManifest ? 'bật (dev)' : 'tắt' }} ·
        timeout mặc định: {{ store.providerConfig?.defaultTimeoutMs ?? '—' }} ms
      </p>
    </Card>

    <Card>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 class="font-semibold">Nguồn version do bạn cung cấp</h3>
          <p class="mt-1 text-xs text-muted-foreground">
            Cho app portable không có endpoint xác nhận. Hub thử JSON releases API → số version
            trong filename URL → HTML trang web. Chỉ đọc khi bạn bấm "Kiểm tra trên web"; không tải
            hay cài file.
          </p>
        </div>
        <Button variant="outline" size="sm" :disabled="store.isLoading" @click="saveWebUrls">
          <Save class="h-4 w-4" aria-hidden="true" /> Lưu URL
        </Button>
      </div>

      <div class="mt-4 grid gap-2 sm:grid-cols-[1fr_2fr_auto]">
        <label for="web-url-app" class="sr-only">Tên app</label>
        <input
          id="web-url-app"
          v-model="webUrlApp"
          type="text"
          placeholder="Antigravity"
          class="h-9 w-full rounded-md border border-input bg-background px-3 text-sm focus-visible:ring-2 focus-visible:ring-ring"
        />
        <label for="web-url-value" class="sr-only">URL trang web hoặc download</label>
        <input
          id="web-url-value"
          v-model="webUrlValue"
          type="url"
          placeholder="https://example.com/Antigravity-1.8.2-x64.exe"
          class="h-9 w-full rounded-md border border-input bg-background px-3 font-mono text-xs focus-visible:ring-2 focus-visible:ring-ring"
        />
        <Button type="button" variant="secondary" size="sm" @click="addWebUrl">Thêm</Button>
      </div>

      <ul v-if="webUrls.length > 0" class="mt-4 space-y-2">
        <li
          v-for="item in webUrls"
          :key="item.appName"
          class="flex items-center justify-between gap-3 rounded-md border border-border px-3 py-2 text-sm"
        >
          <span class="font-medium">{{ item.appName }}</span>
          <span class="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground" :title="item.url">
            {{ item.url }}
          </span>
          <Button type="button" variant="ghost" size="sm" @click="removeWebUrl(item.appName)">
            Xóa
          </Button>
        </li>
      </ul>
      <p v-else class="mt-4 text-xs text-muted-foreground">Chưa có URL nào.</p>
      <p v-if="webUrlMessage" class="mt-3 text-xs text-primary" role="status">{{ webUrlMessage }}</p>
    </Card>

    <Card>
      <div class="flex items-center justify-between gap-3">
        <h3 class="flex items-center gap-2 font-semibold">
          <FileJson2 class="h-4 w-4" aria-hidden="true" /> Manifest validator
        </h3>
        <Button variant="outline" size="sm" :disabled="!manifestText.trim()" @click="validateManifest">
          Validate
        </Button>
      </div>
      <p class="mt-1 text-xs text-muted-foreground">
        Dùng để kiểm tra manifest trước khi đưa vào repository; không tự động apply.
      </p>
      <label for="manifest-json" class="sr-only">Package manifest JSON</label>
      <textarea
        id="manifest-json"
        v-model="manifestText"
        rows="8"
        spellcheck="false"
        placeholder='{ "schemaVersion": 1, ... }'
        class="mt-3 w-full rounded-md border border-input bg-background p-3 font-mono text-xs focus-visible:ring-2 focus-visible:ring-ring"
      />
      <p v-if="manifestState === 'valid'" class="mt-2 text-xs text-primary" role="status">
        Manifest hợp lệ.
      </p>
      <p v-else-if="manifestState === 'invalid'" class="mt-2 text-xs text-destructive" role="status">
        Manifest bị từ chối. Xem thông báo lỗi phía trên.
      </p>
      <p v-if="store.error" class="mt-2 font-mono text-xs text-muted-foreground" role="alert">
        {{ store.error.code }} — {{ store.error.message }}
      </p>
    </Card>
  </div>
</template>
