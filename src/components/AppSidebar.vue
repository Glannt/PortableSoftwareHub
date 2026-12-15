<script setup lang="ts">
import {
  AppWindow,
  Compass,
  LayoutDashboard,
  Package,
  Radar,
  RefreshCw,
  Settings,
} from 'lucide-vue-next';

const nav = [
  { to: '/', label: 'Dashboard', icon: LayoutDashboard },
  { to: '/inventory', label: 'Inventory', icon: AppWindow },
  { to: '/scan', label: 'Scanner', icon: Radar },
  { to: '/updates', label: 'Update Center', icon: RefreshCw },
  { to: '/apps', label: 'Ứng dụng', icon: Package },
  { to: '/discover', label: 'Discover', icon: Compass },
  { to: '/settings', label: 'Settings', icon: Settings },
];
</script>

<template>
  <aside class="flex w-60 shrink-0 flex-col border-r border-border bg-card/40 p-4">
    <div class="mb-8 flex items-center gap-3 px-2">
      <div class="grid h-9 w-9 place-items-center rounded-md bg-primary text-primary-foreground">
        <Radar class="h-5 w-5" aria-hidden="true" />
      </div>
      <div>
        <p class="text-sm font-semibold">Portable Hub</p>
        <p class="text-xs text-muted-foreground">v0.1.0 · local-first</p>
      </div>
    </div>

    <nav aria-label="Điều hướng chính" class="space-y-1">
      <RouterLink
        v-for="item in nav"
        :key="item.to"
        :to="item.to"
        active-class="bg-accent text-accent-foreground"
        class="flex items-center gap-3 rounded-md px-3 py-2 text-sm text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
      >
        <component :is="item.icon" class="h-4 w-4" aria-hidden="true" />
        <span>{{ item.label }}</span>
      </RouterLink>
    </nav>

    <div class="mt-auto rounded-md border border-border bg-background/60 p-3 text-xs text-muted-foreground">
      <p class="font-medium text-foreground">M1 · Foundation</p>
      <p class="mt-1">SQLite + IPC + design system đã sẵn sàng.</p>
    </div>
  </aside>
</template>
