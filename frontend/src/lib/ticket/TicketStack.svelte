<script lang="ts">
  import { formatPrice } from '$lib/api';
  import { prefersReducedMotion } from 'svelte/motion';
  import { fly } from 'svelte/transition';
  import type { Paper, Shape } from './design';
  import Punch from './Punch.svelte';
  import Ticket from './Ticket.svelte';

  // One printed card per ticket, the last ones lying on top.
  let {
    paper,
    punch,
    event,
    when,
    buyer = '',
    paid = false,
    items,
  }: {
    paper: Paper;
    punch: Shape;
    event: string;
    when: string;
    buyer?: string;
    paid?: boolean;
    items: { name: string; quantity: number; price_cents: number }[];
  } = $props();

  const SHOWN = 5;
  const tickets = $derived(items.flatMap((item) => Array.from({ length: item.quantity }, () => item)));
</script>

<div class="ticket-stack" role="group" aria-label="Ihre Karten">
  {#each tickets.slice(-SHOWN) as ticket, i (i)}
    <!-- The CSS rule for reduced motion does not reach Svelte's transitions. -->
    <div class="lay" transition:fly={{ y: -40, duration: prefersReducedMotion.current ? 0 : 300 }}>
      <Ticket {paper} small>
        {#snippet main()}
          <span class="ticket-title">{event}</span>
          <small>{when}</small>
          {#if buyer}<span class="ticket-name">{buyer}</span>{/if}
          <small>{ticket.name}</small>
        {/snippet}
        {#snippet stub()}
          <Punch shape={punch} on={paid} />
          <small class="mt-2">{formatPrice(ticket.price_cents)}</small>
        {/snippet}
      </Ticket>
    </div>
  {:else}
    <p class="m-0 py-10 text-center text-muted-foreground">Hier liegen gleich Ihre Karten.</p>
  {/each}
  {#if tickets.length > SHOWN}
    <p class="m-0 mt-2 text-center text-sm text-muted-foreground">und {tickets.length - SHOWN} weitere</p>
  {/if}
</div>
