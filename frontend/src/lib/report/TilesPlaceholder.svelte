<script lang="ts">
  import { Skeleton } from '$lib/components/ui/skeleton';
  import { card, columns, LABELS, span, type Arrangement } from './layout';

  // The tiles before their figures are there: same grid, same lines, so that nothing moves when they arrive.
  let { tiles, wide }: Arrangement = $props();
</script>

<div class="@container" aria-hidden="true">
  <div class={columns({ tiles, wide })}>
    {#each tiles as id (id)}
      <div class="{card} {span(wide.includes(id))}" data-skeleton="tile">
        <span class="block text-sm text-muted-foreground hyphens-auto">{LABELS[id]}</span>
        <span class="block text-[1.35rem] leading-tight @[32rem]:text-[1.6rem]"><Skeleton class="inline-block h-[0.8em] w-16" /></span>
        <span class="mt-1 block min-h-[3lh] text-sm @[44rem]:min-h-[2lh]"><Skeleton class="inline-block h-[0.8em] w-3/4" /></span>
      </div>
    {/each}
  </div>
</div>
