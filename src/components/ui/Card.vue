<script setup lang="ts">
import { cn } from '@/lib/utils';

const props = withDefaults(defineProps<{ padded?: boolean }>(), { padded: true });
</script>

<template>
  <section
    :class="
      cn(
        'rounded-lg border border-border bg-card text-card-foreground shadow-sm',
        props.padded && 'p-5',
      )
    "
  >
    <slot />
  </section>
</template>
