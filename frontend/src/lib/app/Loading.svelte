<script lang="ts">
  import { onMount } from 'svelte';
  import type { Snippet } from 'svelte';
  import { Skeleton } from '$lib/components/ui/skeleton';

  // Placeholder in the shape of a list (or of the page), seen only after 200 ms so fast pages do not flicker; the
  // shape of a page takes its room at once. When loading takes longer than half a second the printer lies on top
  // of it, so nothing moves.
  let { rows = 3, shape }: { rows?: number; shape?: Snippet } = $props();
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

<div role="status" class="relative flex min-h-19 flex-col gap-3">
  <span class="sr-only">Wird geladen</span>
  {#if shape}
    <div class={visible ? '' : 'invisible'}>{@render shape()}</div>
  {:else if visible}
    {#each { length: rows }, i (i)}
      <Skeleton class="h-16 w-full motion-reduce:animate-none" />
    {/each}
  {/if}
  {#if printing}
    <div class="printer absolute! top-0 left-1/2 z-10 -translate-x-1/2" data-printer aria-hidden="true"><i></i></div>
  {/if}
</div>
