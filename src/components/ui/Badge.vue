<script setup lang="ts">
import { cn } from '@/lib/utils';

const props = withDefaults(
  defineProps<{ variant?: 'default' | 'secondary' | 'outline' | 'warning' | 'danger' }>(),
  { variant: 'default' },
);

const variants: Record<string, string> = {
  default: 'border-primary/30 bg-primary/15 text-primary',
  secondary: 'border-border bg-secondary text-secondary-foreground',
  outline: 'border-border bg-transparent text-muted-foreground',
  warning: 'border-amber-500/30 bg-amber-500/15 text-amber-300',
  danger: 'border-destructive/40 bg-destructive/15 text-destructive',
};
</script>

<template>
  <span
    :class="
      cn(
        'inline-flex items-center rounded-full border px-2 py-0.5 text-xs font-medium',
        variants[props.variant],
      )
    "
  >
    <slot />
  </span>
</template>
