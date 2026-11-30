<script setup lang="ts">
import { computed } from 'vue';
import { Database, Layers3, Radar, ShieldCheck } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import Card from '@/components/ui/Card.vue';
import Badge from '@/components/ui/Badge.vue';

const store = useAppStore();

const stats = computed(() => [
  { label: 'Backend', value: store.isHealthy ? 'Online' : 'Offline', hint: 'Tauri IPC + SQLx', icon: ShieldCheck },
  { label: 'Installations', value: String(store.installationCount), hint: 'Từ inventory', icon: Layers3 },
  { label: 'Scan sessions', value: String(store.sessions.length), hint: 'Quick · Deep · Resume', icon: Radar },
  { label: 'Repositories', value: String(store.repositories.length), hint: 'Provider framework', icon: Database },
]);
</script>

<template>
  <div class="space-y-6">
    <div>
      <h2 class="text-2xl font-semibold tracking-tight">Tổng quan hệ thống</h2>
      <p class="mt-1 text-sm text-muted-foreground">
        M2 Inventory & Scanner: multi-stage scan, confidence, reconciliation, checkpoint.
      </p>
    </div>

    <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
      <Card v-for="item in stats" :key="item.label">
        <div class="flex items-start justify-between">
          <div>
            <p class="text-xs uppercase tracking-wide text-muted-foreground">{{ item.label }}</p>
            <p class="mt-2 text-2xl font-semibold">{{ item.value }}</p>
            <p class="mt-1 text-xs text-muted-foreground">{{ item.hint }}</p>
          </div>
          <component :is="item.icon" class="h-5 w-5 text-primary" aria-hidden="true" />
        </div>
      </Card>
    </div>

    <div class="grid gap-4 lg:grid-cols-2">
      <Card>
        <div class="mb-4 flex items-center justify-between">
          <h3 class="font-semibold">Trạng thái backend</h3>
          <Badge :variant="store.isHealthy ? 'default' : 'danger'">
            {{ store.isHealthy ? 'healthy' : 'unavailable' }}
          </Badge>
        </div>
        <dl class="space-y-2 text-sm">
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Version</dt>
            <dd class="font-mono text-xs">{{ store.health?.version ?? '—' }}</dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Migrations applied</dt>
            <dd class="font-mono text-xs">{{ store.health?.migrations ?? '—' }}</dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Database</dt>
            <dd class="max-w-[60%] truncate font-mono text-xs" :title="store.health?.database">
              {{ store.health?.database ?? '—' }}
            </dd>
          </div>
          <div class="flex justify-between gap-4">
            <dt class="text-muted-foreground">Config</dt>
            <dd class="max-w-[60%] truncate font-mono text-xs" :title="store.health?.configPath">
              {{ store.health?.configPath ?? '—' }}
            </dd>
          </div>
        </dl>
      </Card>

      <Card>
        <div class="mb-4 flex items-center justify-between">
          <h3 class="font-semibold">Product release gate</h3>
          <Badge variant="warning">MVP chưa đóng</Badge>
        </div>
        <p class="text-sm text-muted-foreground">
          15 tiêu chí nghiệm thu MVP. Scanner đã có mặt; provider và update engine được triển khai ở M3–M7.
        </p>
        <div class="mt-4 h-2 w-full overflow-hidden rounded-full bg-muted" role="progressbar" aria-valuenow="0" aria-valuemin="0" aria-valuemax="15">
          <div class="h-full w-0 bg-primary" />
        </div>
        <p class="mt-2 text-xs text-muted-foreground">0 / 15 pass</p>
      </Card>
    </div>
  </div>
</template>
