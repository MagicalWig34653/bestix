<script lang="ts">
  import { CircleCheck, CircleX, TriangleAlert } from '@lucide/svelte';
  import type { Snippet } from 'svelte';

  // Success, warning and error: each has its own symbol and colour, also next to the green buttons.
  let {
    kind,
    title = '',
    class: className = '',
    children,
  }: { kind: 'success' | 'warning' | 'error'; title?: string; class?: string; children: Snippet } = $props();

  const looks = {
    success: { icon: CircleCheck, classes: 'bg-success-bg text-success' },
    warning: { icon: TriangleAlert, classes: 'bg-warning-bg text-warning' },
    error: { icon: CircleX, classes: 'bg-destructive-bg text-destructive' },
  };
  const look = $derived(looks[kind]);
</script>

<div role={kind === 'error' ? 'alert' : 'status'} data-notice={kind} class="flex items-start gap-3 rounded-xl p-3 {look.classes} {className}">
  <look.icon class="mt-0.5 shrink-0" size={20} aria-hidden="true" />
  <div class="min-w-0 flex-1 text-foreground">
    {#if title}<p class="m-0 font-semibold">{title}</p>{/if}
    {@render children()}
  </div>
</div>
