<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Paper } from './design';

  // Two paper halves with bitten corners, joined at the tear line.
  let {
    paper,
    href,
    small = false,
    class: cls = '',
    main,
    stub,
  }: { paper: Paper | 'none'; href?: string; small?: boolean; class?: string; main: Snippet; stub: Snippet } = $props();
</script>

<svelte:element this={href ? 'a' : 'div'} {href} class="tw {cls}" data-ticket data-paper={paper}>
  <div class="tk" class:tk-small={small}>
    <div class="tm">{@render main()}</div>
    <div class="ts">{@render stub()}</div>
  </div>
</svelte:element>
