<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Download, Play, RefreshCw, Square } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import Card from '@/components/ui/Card.vue';
import Badge from '@/components/ui/Badge.vue';
import Button from '@/components/ui/Button.vue';
import type { InstallerKindDTO, UpdatePreviewDTO } from '@/lib/types';

const store = useAppStore();

const selectedId = ref('');
const installerKind = ref<InstallerKindDTO>('nsis');
const preview = ref<UpdatePreviewDTO | null>(null);
const prepareConsent = ref(false);
const executeConsent = ref(false);

const job = computed(() => store.activeUpdateJob);
const canPrepare = computed(
  () =>
    Boolean(selectedId.value) &&
    preview.value?.canInstall === true &&
    !store.updateBusy &&
    !['queued', 'staging', 'verifying', 'applying'].includes(job.value?.state ?? ''),
);
const canExecute = computed(
  () =>
    job.value?.state === 'verifying' &&
    !store.updateBusy &&
    job.value.signatureStatus === 'verified',
);

watch(
  () => store.installations,
  (items) => {
    if (!selectedId.value && items.length) selectedId.value = items[0]!.id;
  },
  { immediate: true },
);

// Preview chỉ đọc local/cache — không tải, không thực thi — nên tự chạy khi chọn app.
watch(
  [selectedId, installerKind],
  async () => {
    preview.value = null;
    prepareConsent.value = false;
    executeConsent.value = false;
    if (!selectedId.value) return;
    preview.value = await store.previewUpdate(selectedId.value, installerKind.value);
  },
  { immediate: true },
);

async function runPreview(): Promise<void> {
  if (!selectedId.value) return;
  prepareConsent.value = false;
  executeConsent.value = false;
  preview.value = await store.previewUpdate(selectedId.value, installerKind.value);
}

async function runPrepare(): Promise<void> {
  if (!canPrepare.value || !preview.value) return;
  const result = await store.prepareUpdate({
    installationId: selectedId.value,
    consent: prepareConsent.value,
    installerKind: installerKind.value,
    expectedSha256: preview.value.expectedSha256,
  });
  if (result) prepareConsent.value = false;
}

async function runExecute(): Promise<void> {
  if (!canExecute.value || !job.value) return;
  const result = await store.executeUpdate({
    jobId: job.value.id,
    consent: executeConsent.value,
  });
  if (result) executeConsent.value = false;
}

async function runCancel(): Promise<void> {
  if (!job.value) return;
  await store.cancelUpdate(job.value.id);
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Update Center</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Luồng có kiểm soát: preview → consent + grant → tải/xác thực → chạy silent install. Không tự
        cập nhật nền; mỗi app được xác nhận riêng.
      </p>
    </div>

    <Card>
      <h3 class="mb-4 font-semibold">Chuẩn bị update</h3>
      <div class="grid gap-3 text-sm sm:grid-cols-2">
        <label class="block">
          <span class="mb-1 block text-xs text-muted-foreground">Ứng dụng</span>
          <select
            v-model="selectedId"
            class="w-full rounded-md border border-input bg-background px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <option value="" disabled>Chọn một installation…</option>
            <option v-for="item in store.installations" :key="item.id" :value="item.id">
              {{ item.applicationName }} — {{ item.installedVersion?.trim() || '?' }}
            </option>
          </select>
        </label>
        <label class="block">
          <span class="mb-1 block text-xs text-muted-foreground">Bộ cài đặt</span>
          <select
            v-model="installerKind"
            class="w-full rounded-md border border-input bg-background px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <option value="msi">MSI — msiexec /qn</option>
            <option value="inno">Inno Setup — /VERYSILENT /NORESTART</option>
            <option value="nsis">NSIS — /S</option>
          </select>
        </label>
      </div>

      <div class="mt-4 flex flex-wrap gap-2">
        <Button variant="outline" :disabled="!selectedId || store.updateBusy" @click="runPreview">
          <RefreshCw class="h-4 w-4" aria-hidden="true" /> Preview
        </Button>
      </div>

      <div v-if="preview" class="mt-4 space-y-3">
        <dl class="grid gap-2 rounded-md border border-border p-3 text-xs sm:grid-cols-2">
          <div class="flex justify-between gap-3">
            <dt class="text-muted-foreground">Version hiện tại</dt>
            <dd class="font-mono">{{ preview.currentVersion?.trim() || '?' }}</dd>
          </div>
          <div class="flex justify-between gap-3">
            <dt class="text-muted-foreground">Version mới nhất</dt>
            <dd class="font-mono">{{ preview.latestVersion?.trim() || '?' }}</dd>
          </div>
          <div class="flex min-w-0 justify-between gap-3 sm:col-span-2">
            <dt class="shrink-0 text-muted-foreground">URL installer</dt>
            <dd class="min-w-0 truncate font-mono" :title="preview.downloadUrl">
              {{ preview.downloadUrl ?? '—' }}
            </dd>
          </div>
          <div class="flex min-w-0 justify-between gap-3 sm:col-span-2">
            <dt class="shrink-0 text-muted-foreground">SHA-256 mong đợi</dt>
            <dd class="min-w-0 truncate font-mono" :title="preview.expectedSha256">
              {{ preview.expectedSha256 ?? '—' }}
            </dd>
          </div>
        </dl>

        <div class="rounded-md bg-muted px-3 py-2">
          <p class="mb-1 text-xs uppercase tracking-wide text-muted-foreground">Dry-run — argv sẽ chạy</p>
          <code class="block break-all font-mono text-xs">{{ preview.commandPreview.join(' ') }}</code>
        </div>

        <ul v-if="preview.blockers.length" class="space-y-1 text-xs text-destructive">
          <li v-for="blocker in preview.blockers" :key="blocker">• {{ blocker }}</li>
        </ul>

        <label v-if="preview.canInstall" class="flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            class="mt-1 h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
            :checked="prepareConsent"
            :disabled="store.updateBusy"
            @change="prepareConsent = ($event.target as HTMLInputElement).checked"
          />
          <span>
            Tôi xác nhận tải installer này và kiểm tra SHA-256 + chữ ký số.
            <span class="block text-xs text-muted-foreground">
              Chỉ app này; không tải nền và không thay đổi ứng dụng khác.
            </span>
          </span>
        </label>

        <Button :disabled="!canPrepare || !prepareConsent" @click="runPrepare">
          <Download class="h-4 w-4" aria-hidden="true" /> Tải &amp; xác thực
        </Button>
      </div>

      <div v-if="job" class="mt-5 border-t border-border pt-4">
        <div class="flex flex-wrap items-center gap-2">
          <h4 class="text-sm font-medium">Job {{ job.id }}</h4>
          <Badge :variant="job.state === 'completed' ? 'default' : 'secondary'">{{ job.state }}</Badge>
          <span v-if="job.actualSha256" class="font-mono text-xs text-muted-foreground">
            SHA-256 {{ job.actualSha256.slice(0, 12) }}… · {{ job.signatureStatus }}
          </span>
        </div>

        <div v-if="job.commandPreview?.length" class="mt-2 rounded-md bg-muted px-3 py-2">
          <code class="block break-all font-mono text-xs">{{ job.commandPreview.join(' ') }}</code>
        </div>

        <div class="mt-4 flex flex-wrap items-center gap-3">
          <Button
            v-if="canExecute"
            :disabled="!executeConsent"
            @click="runExecute"
          >
            <Play class="h-4 w-4" aria-hidden="true" /> Chạy silent install
          </Button>
          <Button
            v-if="['queued', 'staging', 'verifying', 'applying'].includes(job.state)"
            variant="outline"
            @click="runCancel"
          >
            <Square class="h-4 w-4" aria-hidden="true" /> Huỷ job
          </Button>
        </div>

        <label v-if="canExecute" class="mt-3 flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            class="mt-1 h-4 w-4 rounded border-border accent-[hsl(var(--primary))]"
            :checked="executeConsent"
            :disabled="store.updateBusy"
            @change="executeConsent = ($event.target as HTMLInputElement).checked"
          />
          <span>
            Xác nhận lại lần cuối: chạy lệnh trên với quyền người dùng hiện tại (không elevate).
          </span>
        </label>
      </div>

      <p v-if="store.error" class="mt-4 text-xs text-destructive">
        {{ store.error.code }} — {{ store.error.message }}
      </p>
    </Card>

    <Card>
      <div class="mb-4 flex items-center justify-between">
        <h3 class="font-semibold">Lịch sử update</h3>
        <Badge variant="secondary">{{ store.updateHistory.length }} job</Badge>
      </div>
      <div v-if="store.updateHistory.length === 0" class="grid place-items-center py-12 text-center">
        <RefreshCw class="mb-3 h-8 w-8 text-muted-foreground" aria-hidden="true" />
        <p class="text-sm text-muted-foreground">Chưa có update job.</p>
      </div>
      <ul v-else class="space-y-2 text-sm">
        <li
          v-for="item in store.updateHistory"
          :key="item.id"
          class="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
        >
          <span class="font-mono text-xs">
            {{ item.fromVersion ?? '? →' }} → {{ item.toVersion ?? '?' }}
            <span v-if="item.errorCode" class="ml-2 text-destructive">{{ item.errorCode }}</span>
          </span>
          <Badge :variant="item.state === 'completed' ? 'default' : 'secondary'">{{ item.state }}</Badge>
        </li>
      </ul>
    </Card>
  </div>
</template>
