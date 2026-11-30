<script setup lang="ts">
import { CircleAlert, RefreshCw } from 'lucide-vue-next';
import { useAppStore } from '@/stores/app';
import Button from '@/components/ui/Button.vue';

const store = useAppStore();
</script>

<template>
  <header class="flex h-14 shrink-0 items-center justify-between border-b border-border px-6">
    <div>
      <h1 class="text-sm font-semibold">Workspace</h1>
      <p class="text-xs text-muted-foreground">Portable Software Hub · Windows-first</p>
    </div>
    <Button variant="outline" size="sm" :disabled="store.isLoading" @click="store.refresh">
      <RefreshCw class="h-4 w-4" :class="store.isLoading ? 'animate-spin' : ''" aria-hidden="true" />
      Làm mới
    </Button>
  </header>

  <div
    v-if="store.error"
    role="alert"
    class="mx-6 mt-4 flex items-center gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
  >
    <CircleAlert class="h-4 w-4" aria-hidden="true" />
    <span>{{ store.error.code }} — {{ store.error.message }}</span>
  </div>
</template>
