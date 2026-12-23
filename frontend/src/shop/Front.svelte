<script lang="ts">
  import * as Card from '$lib/components/ui/card';
  import { formatPrice, formatStart } from '$lib/api';
  import { pageHeading, type Front } from '$lib/shop/shop.svelte';
  import Punch from '$lib/ticket/Punch.svelte';
  import Ticket from '$lib/ticket/Ticket.svelte';

  let { front, base }: { front: Front; base: string } = $props();
</script>

<h1 class="mt-2 mb-4 text-3xl font-bold tracking-tight outline-none" use:pageHeading={`Veranstaltungen – ${front.organizer.name}`}>Veranstaltungen</h1>
{#if front.events.length === 0}
  <Card.Root>
    <Card.Content>
      <h2 class="m-0 text-lg font-semibold">Zurzeit gibt es keine Karten</h2>
      <p class="m-0 text-muted-foreground">Sobald der Verkauf für eine Veranstaltung beginnt, finden Sie sie hier.</p>
    </Card.Content>
  </Card.Root>
{:else}
  <ul class="event-tickets m-0 flex list-none flex-col gap-4 p-0">
    {#each front.events as event (event.id)}
      <li>
        <Ticket paper={event.paper} href="#{base}/event/{event.id}">
          {#snippet main()}
            <div class="flex items-center gap-3 sm:gap-4">
              <Punch shape={event.punch} on class="pu-large" />
              <div class="min-w-0">
                <h2 class="m-0 text-xl leading-tight break-words sm:text-2xl">{event.name}</h2>
                <p class="m-0 mt-1 text-sm">{formatStart(event.starts_at)}</p>
                <p class="m-0 text-sm text-muted-foreground">{event.location}</p>
              </div>
            </div>
          {/snippet}
          {#snippet stub()}
            {#if event.sold_out}
              <b class="print stub-word">Ausverkauft</b>
            {:else if event.from_cents === 0}
              <b class="print stub-word">Kostenlos</b>
            {:else if event.from_cents !== null}
              <small class="text-muted-foreground">ab</small>
              <span class="print text-xl whitespace-nowrap">{formatPrice(event.from_cents)}</span>
            {/if}
          {/snippet}
        </Ticket>
      </li>
    {/each}
  </ul>
{/if}
