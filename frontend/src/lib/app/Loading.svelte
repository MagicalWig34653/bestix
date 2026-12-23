<script lang="ts">
  import { onMount } from 'svelte';
  import type { Snippet } from 'svelte';
  import { Skeleton } from '$lib/components/ui/skeleton';

  // Placeholder in the shape of a list; only after 200 ms so fast pages do not flicker.
  let { rows = 3, shape }: { rows?: number; shape?: Snippet } = $props();
  let visible = $state(false);
  onMount(() => {
    const timer = setTimeout(() => (visible = true), 200);
    return () => clearTimeout(timer);
  });
</script>

<div role="status" class="flex flex-col gap-3">
  <span class="sr-only">Wird geladen</span>
  {#if visible && shape}
    {@render shape()}
  {:else if visible}
    {#each { length: rows }, i (i)}
      <Skeleton class="h-16 w-full motion-reduce:animate-none" />
    {/each}
  {/if}
</div>
