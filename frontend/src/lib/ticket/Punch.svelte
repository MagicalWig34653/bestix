<script lang="ts">
  import { PUNCHES, type Shape } from './design';

  // A hole means paid (on a ticket) or on sale (on an event); dashed means still to come.
  let { shape, on = false, class: cls = '' }: { shape: Shape; on?: boolean; class?: string } = $props();
  const path = $derived(PUNCHES[shape].path);
</script>

<svg class="pu {cls}" viewBox="0 0 24 24" aria-hidden="true" data-punch={on ? 'holed' : 'open'} data-shape={shape}>
  {#if on}
    <path class="pu-edge" d={path} />
    <path class="pu-hole" transform="translate(.35 1.3)" d={path} />
    <path class="pu-chip" d={path} />
  {:else}
    <path class="pu-mark" d={path} />
  {/if}
</svg>
