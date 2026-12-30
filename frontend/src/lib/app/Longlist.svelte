<script lang="ts" generics="T">
  import { Button } from '$lib/components/ui/button';
  import type { Snippet } from 'svelte';

  // A list that shows its first entries and the next ones on request. `row` renders one <li>.
  const STEP = 10;
  let { items, key, label, row }: { items: T[]; key: (item: T) => number; label: string; row: Snippet<[T]> } = $props();
  let shown = $state(STEP);
  const rest = $derived(Math.max(0, items.length - shown));
</script>

<ul class="m-0 list-none divide-y p-0" aria-label={label}>
  {#each items.slice(0, shown) as item (key(item))}{@render row(item)}{/each}
</ul>
{#if rest}
  <Button variant="outline" class="mt-3 min-h-11 w-full" onclick={() => (shown += STEP)}>
    {rest === 1 ? '1 weiteren Eintrag anzeigen' : `${Math.min(rest, STEP)} weitere anzeigen`}
  </Button>
{/if}
