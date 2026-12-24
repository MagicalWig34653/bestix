<script lang="ts">
  import { onMount } from 'svelte';
  import type { Snippet } from 'svelte';

  // A page may bring a placeholder in its own shape (after 200 ms). The printer only shows when loading takes
  // longer than half a second.
  let { shape }: { shape?: Snippet } = $props();
  let visible = $state(false);
  let printing = $state(false);
  onMount(() => {
    const timer = setTimeout(() => (visible = true), 200);
    const slow = setTimeout(() => (printing = true), 500);
    return () => {
      clearTimeout(timer);
      clearTimeout(slow);
    };
  });
</script>

<div role="status" class="flex flex-col gap-3">
  <span class="sr-only">Wird geladen</span>
  {#if printing}
    <div class="printer" data-printer aria-hidden="true"><i></i></div>
  {/if}
  {#if visible && shape}
    {@render shape()}
  {/if}
</div>
