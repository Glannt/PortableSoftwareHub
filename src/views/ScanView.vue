<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { FolderOpen, Radar, Trash2 } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import Card from '@/components/ui/Card.vue';
import Badge from '@/components/ui/Badge.vue';
import Button from '@/components/ui/Button.vue';
import type { MappingSuggestionDTO, ScanMode } from '@/lib/types';

const store = useAppStore();
const modes: Array<{ value: ScanMode; label: string }> = [
  { value: 'quick', label: 'Quick — inventory tự động (registry/AppX)' },
  { value: 'deep', label: 'Deep — ổ/thư mục đã chọn' },
  { value: 'incremental', label: 'Incremental — từ checkpoint' },
  { value: 'targeted', label: 'Targeted — đường dẫn cụ thể' },
  { value: 'removable', label: 'Removable — ổ rời' },
];
// Inventory registry/AppX chạy tự động lúc mở app; tab này chỉ nhận diện portable.
const mode = ref<ScanMode>('targeted');
const targetDraft = ref<string[]>([]);
const manualTarget = ref('');
const mappingTargets = ref<Record<string, string>>({});
const suggested = new Set<string>();

function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

watch(
  () => store.scanTargets,
  (value) => {
    targetDraft.value = [...value];
  },
  { immediate: true },
);

// Tự gợi ý mapping ngay sau khi findings được tải. Mỗi finding chỉ gợi ý một lần.
watch(
  () => store.findings,
  async (findings) => {
    for (const finding of findings.slice(0, 20)) {
      const key = `${finding.sessionId}:${finding.id}`;
      if (finding.installationId || suggested.has(key)) continue;
      suggested.add(key);
      await store.suggestMapping(finding.id);
    }
  },
  { immediate: true },
);

async function mergeTargets(paths: string[]): Promise<void> {
  const next = Array.from(
    new Set([...targetDraft.value, ...paths.map((path) => path.trim()).filter(Boolean)]),
  );
  if (await store.saveScanTargets(next)) targetDraft.value = [...store.scanTargets];
}

async function pickFolders(): Promise<void> {
  if (!inTauri()) {
    store.error = {
      code: 'E-UI-000',
      message: 'Folder picker chỉ chạy trong Tauri WebView (`npm run tauri -- dev`).',
      retryable: false,
    };
    return;
  }
  try {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({
      directory: true,
      multiple: true,
      title: 'Chọn thư mục để quét',
    });
    const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
    await mergeTargets(paths);
  } catch (error) {
    store.error = {
      code: 'E-UI-001',
      message: `Không mở được folder picker: ${String(error)}`,
      retryable: false,
    };
  }
}

async function addManualTarget(): Promise<void> {
  const value = manualTarget.value.trim();
  if (!value) return;
  await mergeTargets([value]);
  manualTarget.value = '';
}

async function removeTarget(path: string): Promise<void> {
  if (await store.saveScanTargets(targetDraft.value.filter((item) => item !== path))) {
    targetDraft.value = [...store.scanTargets];
  }
}

const stages = [
  { id: 'P0', name: 'Fast Inventory', detail: 'Registry · AppX · WinGet · Scoop · Start Menu' },
  { id: 'P0', name: 'Deep Discovery', detail: 'Filesystem · PE metadata · portable directories' },
  { id: 'P0', name: 'Enrichment', detail: 'Package ID · provider · version · update capability' },
  { id: 'P0', name: 'Reconciliation', detail: 'Dedup · confidence · link · scan report' },
];

const activeSession = computed(() =>
  store.sessions.find((session) => session.id === store.activeSessionId) ?? null,
);

function statusVariant(status: string): 'default' | 'secondary' | 'warning' | 'danger' {
  if (status === 'completed') return 'default';
  if (status === 'running' || status === 'paused') return 'warning';
  if (status === 'failed' || status === 'cancelled') return 'danger';
  return 'secondary';
}

function confidenceVariant(value: string): 'default' | 'secondary' | 'warning' {
  if (value === 'high') return 'default';
  if (value === 'medium') return 'warning';
  return 'secondary';
}

async function start(): Promise<void> {
  if (mode.value === 'targeted' && targetDraft.value.length === 0) {
    store.error = {
      code: 'E-VAL-001',
      message: 'Targeted scan cần ít nhất một thư mục.',
      retryable: false,
    };
    return;
  }
  await store.startScan({ mode: mode.value, targets: [...targetDraft.value] });
}

async function mapFinding(findingId: string): Promise<void> {
  const installationId = mappingTargets.value[findingId];
  if (!installationId) return;
  await store.setMapping({ findingId, installationId });
}

function applySuggestion(findingId: string, suggestion: MappingSuggestionDTO): Promise<boolean> {
  return store.applySuggestion(findingId, suggestion);
}

function suggestionsFor(findingId: string): MappingSuggestionDTO[] {
  return store.mappingSuggestions[findingId] ?? [];
}

function suggestionStateFor(findingId: string): 'idle' | 'loading' | 'ready' | 'error' {
  return store.mappingSuggestionState[findingId] ?? 'idle';
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Scanner</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        Registry HKLM/HKCU (kể cả WOW6432Node) và AppX/MSIX được quét tự động lúc mở app. Chọn thư mục ở đây chỉ để nhận diện app portable.
      </p>
    </div>

    <div class="grid gap-4 lg:grid-cols-2">
      <Card>
        <h3 class="mb-4 font-semibold">Nhận diện app portable</h3>
        <div class="space-y-3 text-sm">
          <label class="block">
            <span class="mb-1 block text-xs text-muted-foreground">Mode</span>
            <select
              v-model="mode"
              class="w-full rounded-md border border-input bg-background px-3 py-2 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              <option v-for="item in modes" :key="item.value" :value="item.value">{{ item.label }}</option>
            </select>
          </label>
          <div v-if="mode !== 'quick' && mode !== 'removable'" class="space-y-2">
            <span class="mb-1 block text-xs text-muted-foreground">
              Thư mục chứa app portable (được lưu lại giữa các lần mở app)
            </span>
            <div class="flex flex-wrap gap-2">
              <Button size="sm" variant="outline" @click="pickFolders">
                <FolderOpen class="mr-1 h-4 w-4" aria-hidden="true" />
                Chọn thư mục portable…
              </Button>
              <input
                v-model="manualTarget"
                type="text"
                placeholder="D:\PortableApps hoặc nhấn Enter"
                class="min-w-[180px] flex-1 rounded-md border border-input bg-background px-3 py-2 font-mono text-xs focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                @keyup.enter="addManualTarget"
              />
              <Button size="sm" variant="secondary" :disabled="!manualTarget.trim()" @click="addManualTarget">
                Thêm
              </Button>
            </div>
            <ul v-if="targetDraft.length" class="space-y-1">
              <li
                v-for="target in targetDraft"
                :key="target"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-2 py-1 text-xs"
              >
                <span class="min-w-0 truncate font-mono">{{ target }}</span>
                <button
                  type="button"
                  class="rounded p-1 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  :aria-label="`Xóa thư mục ${target}`"
                  @click="removeTarget(target)"
                >
                  <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              </li>
            </ul>
            <p v-else class="text-xs text-muted-foreground">
              Chưa chọn thư mục — hãy chọn thư mục chứa file PE cần nhận diện.
            </p>
          </div>
          <div class="flex flex-wrap gap-2">
            <Button :disabled="store.scanBusy" @click="start">Nhận diện thư mục</Button>
            <Button
              v-if="store.activeSessionId && store.scanBusy"
              variant="outline"
              @click="store.cancelScan(store.activeSessionId!)"
            >
              Cancel
            </Button>
            <Button
              v-if="activeSession && ['cancelled', 'failed', 'paused'].includes(activeSession.status)"
              variant="secondary"
              @click="store.resumeScan(activeSession.id)"
            >
              Resume
            </Button>
          </div>
          <p v-if="store.progress" class="rounded-md bg-muted px-3 py-2 font-mono text-xs">
            {{ store.progress.stage }} · {{ store.progress.status }} ·
            {{ store.progress.filesSeen }} files · {{ store.progress.findings }} findings
          </p>
          <p v-if="store.error" class="text-xs text-destructive">
            {{ store.error.code }} — {{ store.error.message }}
          </p>
        </div>
      </Card>

      <Card>
        <div class="mb-4 flex items-center justify-between">
          <h3 class="font-semibold">Scan sessions</h3>
          <Badge variant="secondary">{{ store.sessions.length }}</Badge>
        </div>
        <div v-if="store.sessions.length === 0" class="grid place-items-center py-10 text-center">
          <Radar class="mb-3 h-8 w-8 text-muted-foreground" aria-hidden="true" />
          <p class="text-sm text-muted-foreground">Chưa có session nào.</p>
        </div>
        <ul v-else class="space-y-2 text-sm">
          <li v-for="session in store.sessions" :key="session.id">
            <button
              type="button"
              class="flex w-full items-center justify-between rounded-md border px-3 py-2 text-left transition-colors hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              :class="session.id === store.activeSessionId ? 'border-primary bg-accent' : 'border-border'"
              @click="store.loadSession(session.id)"
            >
              <span class="font-mono text-xs">
                {{ session.mode }} · {{ session.findingsCount }} findings
              </span>
              <Badge :variant="statusVariant(session.status)">{{ session.status }}</Badge>
            </button>
          </li>
        </ul>
      </Card>
    </div>

    <Card>
      <h3 class="mb-4 font-semibold">Pipeline</h3>
      <ol class="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <li v-for="stage in stages" :key="stage.name" class="rounded-md border border-border px-3 py-2">
          <Badge variant="outline">{{ stage.id }}</Badge>
          <p class="mt-2 text-sm font-medium">{{ stage.name }}</p>
          <p class="text-xs text-muted-foreground">{{ stage.detail }}</p>
        </li>
      </ol>
    </Card>

    <Card v-if="store.report">
      <h3 class="mb-3 font-semibold">Scan report</h3>
      <p class="mb-3 text-xs text-muted-foreground">
        {{ store.report.filesSeen }} files · {{ store.report.findings }} findings ·
        errors: {{ JSON.stringify(store.report.errors) }}
      </p>
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead class="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
            <tr>
              <th scope="col" class="px-3 py-2">Volume</th>
              <th scope="col" class="px-3 py-2">Status</th>
              <th scope="col" class="px-3 py-2">Files</th>
              <th scope="col" class="px-3 py-2">Findings</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="drive in store.report.perDrive" :key="drive.volume" class="border-b border-border/60 last:border-0">
              <td class="px-3 py-2 font-mono text-xs">{{ drive.volume }}</td>
              <td class="px-3 py-2">{{ drive.status }}</td>
              <td class="px-3 py-2">{{ drive.filesSeen }}</td>
              <td class="px-3 py-2">{{ drive.findings }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </Card>

    <Card :padded="false">
      <div class="flex items-center justify-between border-b border-border px-5 py-3">
        <h3 class="font-semibold">Findings</h3>
        <Badge variant="outline">{{ store.findings.length }}</Badge>
      </div>
      <div class="overflow-x-auto">
        <table class="w-full text-left text-sm">
          <thead class="border-b border-border text-xs uppercase tracking-wide text-muted-foreground">
            <tr>
              <th scope="col" class="px-5 py-3">Name</th>
              <th scope="col" class="px-5 py-3">Source</th>
              <th scope="col" class="px-5 py-3">Confidence</th>
              <th scope="col" class="px-5 py-3">Status</th>
              <th scope="col" class="px-5 py-3">Mapping</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="finding in store.findings" :key="finding.id" class="border-b border-border/60 last:border-0">
              <td class="px-5 py-3">
                <p class="font-medium">{{ finding.rawName }}</p>
                <p class="font-mono text-xs text-muted-foreground">{{ finding.rawPath ?? '—' }}</p>
              </td>
              <td class="px-5 py-3 text-xs text-muted-foreground">{{ finding.source }}</td>
              <td class="px-5 py-3">
                <Badge :variant="confidenceVariant(finding.confidence)">
                  {{ finding.confidence }} · {{ finding.confidenceScore.toFixed(2) }}
                </Badge>
              </td>
              <td class="px-5 py-3 text-xs">{{ finding.status }}</td>
              <td class="px-5 py-3">
                <span v-if="finding.installationId" class="font-mono text-xs text-muted-foreground">linked</span>
                <div v-else class="max-w-[380px] space-y-2">
                  <div
                    v-if="suggestionsFor(finding.id).length"
                    class="rounded-md border border-border bg-muted/40 px-2 py-2"
                  >
                    <div class="flex items-center justify-between gap-2">
                      <span class="text-xs font-medium">{{ suggestionsFor(finding.id)[0]?.displayName }}</span>
                      <Badge variant="outline">{{ suggestionsFor(finding.id)[0]?.score.toFixed(2) }}</Badge>
                    </div>
                    <p class="mt-1 text-xs text-muted-foreground">
                      {{ suggestionsFor(finding.id)[0]?.reason }}
                    </p>
                    <details class="mt-2 text-xs">
                      <summary class="cursor-pointer text-muted-foreground">
                        Tất cả gợi ý & bản đồ lưu trữ
                      </summary>
                      <ul class="mt-2 space-y-2">
                        <li
                          v-for="(item, index) in suggestionsFor(finding.id)"
                          :key="`${item.source}-${index}`"
                          class="rounded-md border border-border px-2 py-1"
                        >
                          <p>{{ item.source }} · {{ item.displayName }} · {{ item.score.toFixed(2) }}</p>
                          <p class="text-muted-foreground">{{ item.reason }}</p>
                          <template v-if="item.storageProfile">
                            <p class="mt-1">Installed: {{ item.storageProfile.installedPaths.join(' | ') }}</p>
                            <p>Portable: {{ item.storageProfile.portablePaths.join(' | ') }}</p>
                            <p class="text-muted-foreground">{{ item.storageProfile.note }}</p>
                          </template>
                        </li>
                      </ul>
                    </details>
                    <Button
                      v-if="suggestionsFor(finding.id)[0]?.installationId || suggestionsFor(finding.id)[0]?.applicationId"
                      size="sm"
                      class="mt-2"
                      @click="applySuggestion(finding.id, suggestionsFor(finding.id)[0]!)"
                    >
                      Áp dụng gợi ý
                    </Button>
                    <p v-else class="mt-2 text-xs text-muted-foreground">
                      Chỉ nhận diện — chưa có installation trong DB để gán.
                    </p>
                  </div>
                  <p
                    v-else-if="suggestionStateFor(finding.id) === 'loading'"
                    class="text-xs text-muted-foreground"
                  >
                    Đang tìm gợi ý…
                  </p>
                  <p
                    v-else-if="suggestionStateFor(finding.id) === 'error'"
                    class="text-xs text-muted-foreground"
                  >
                    Không lấy được gợi ý — dùng Gán tay bên dưới.
                  </p>
                  <p v-else class="text-xs text-muted-foreground">
                    Không có application/installation trùng khớp — chỉ nhận diện. Dùng Gán tay nếu cần liên kết.
                  </p>
                  <div class="flex items-center gap-2">
                    <select
                      v-model="mappingTargets[finding.id]"
                      class="max-w-[220px] rounded-md border border-input bg-background px-2 py-1 text-xs focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      aria-label="Chọn installation để gán tay"
                    >
                      <option value="">Gán tay…</option>
                      <option v-for="installation in store.installations" :key="installation.id" :value="installation.id">
                        {{ installation.applicationName }} — {{ installation.installPath }}
                      </option>
                    </select>
                    <Button size="sm" variant="outline" :disabled="!mappingTargets[finding.id]" @click="mapFinding(finding.id)">
                      Gán
                    </Button>
                  </div>
                </div>
              </td>
            </tr>
            <tr v-if="store.findings.length === 0">
              <td colspan="5" class="px-5 py-10 text-center text-sm text-muted-foreground">
                Chọn một session để xem findings.
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </Card>
  </div>
</template>
