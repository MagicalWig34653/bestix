<script lang="ts">
  import { CalendarDays, Plus } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatStart, type EventSummary } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import Punch from '$lib/ticket/Punch.svelte';
  import TicketSkeleton from '$lib/ticket/TicketSkeleton.svelte';
  import Ticket from '$lib/ticket/Ticket.svelte';

  const load = () => api<EventSummary[]>(`/events?organizer=${app.organizer!.id}`);
  onDestroy(() => (app.flash = ''));
</script>

{#snippet tickets(list: EventSummary[], label: string)}
  <ul class="event-tickets m-0 flex list-none flex-col gap-4 p-0" aria-label={label}>
    {#each list as event (event.id)}
      {@const published = event.status === 'published'}
      {@const onSale = published && !event.past}
      <li>
        <Ticket paper={event.paper} href="#/events/{event.id}">
          {#snippet main()}
            <div class="flex items-center gap-3 sm:gap-4">
              <Punch shape={event.punch} on={onSale} class="pu-large" />
              <div class="min-w-0">
                <h2 class="m-0 text-lg leading-tight break-words sm:text-2xl">{event.name}</h2>
                <p class="m-0 mt-1 text-sm">{formatStart(event.starts_at)}</p>
                <p class="m-0 text-sm text-muted-foreground">{event.location}</p>
                {#if onSale}<p class="m-0 text-sm font-semibold">Veröffentlicht</p>{/if}
              </div>
            </div>
          {/snippet}
          {#snippet stub()}
            {#if event.past}
              <b class="print stub-word">Vorbei</b>
              <small class="text-muted-foreground">
                {published ? `${event.sold} ${event.sold === 1 ? 'Karte' : 'Karten'} verkauft` : 'nie im Verkauf'}
              </small>
            {:else if published}
              <span class="print text-3xl leading-none">{event.sold}</span>
              {#if event.capacity !== null}
                <span class="meter" style="--share:{event.capacity ? (event.sold / event.capacity) * 100 : 0}" aria-hidden="true"></span>
                <small class="text-muted-foreground">von {event.capacity} {event.capacity === 1 ? 'Karte' : 'Karten'}</small>
              {:else}
                <small class="text-muted-foreground">Karten</small>
              {/if}
            {:else}
              <b class="print stub-word">Entwurf</b>
              <small class="text-muted-foreground">nicht im Verkauf</small>
            {/if}
          {/snippet}
        </Ticket>
      </li>
    {/each}
  </ul>
{/snippet}

<Page title="Veranstaltungen">
  {#snippet actions()}
    {#if app.may('events.manage')}
      <Button href="#/events/new" class="h-auto min-h-11 max-w-full py-2 whitespace-normal"><Plus size={18} aria-hidden="true" />Neue Veranstaltung</Button>
    {/if}
  {/snippet}
  {#if app.flash}<Notice kind="success" class="mb-4">{app.flash}</Notice>{/if}
  <Load {load}>
    {#snippet shape()}
      <div class="event-tickets flex flex-col gap-4"><TicketSkeleton /><TicketSkeleton /><TicketSkeleton /></div>
    {/snippet}
    {#snippet children(events)}
      {#if events.length === 0}
        <Card.Root>
          <Card.Content class="flex flex-col items-center gap-2 py-8 text-center">
            <CalendarDays class="text-ink" size={40} aria-hidden="true" />
            <h2 class="m-0 text-lg font-semibold">Noch keine Veranstaltung</h2>
            <p class="m-0 text-muted-foreground">
              {app.may('events.manage')
                ? 'Legen Sie mit „Neue Veranstaltung“ die erste an: Name, Datum, Ort und eine Kartenart mit Preis genügen.'
                : 'Sobald jemand eine anlegt, steht sie hier.'}
            </p>
          </Card.Content>
        </Card.Root>
      {:else}
        {@const coming = events.filter((e) => !e.past)}
        {@const past = events.filter((e) => e.past)}
        {#if coming.length}{@render tickets(coming, 'Kommende Veranstaltungen')}{/if}
        {#if past.length}
          <h2 class="mt-8 mb-3 text-lg font-semibold first:mt-0">Vergangene Veranstaltungen</h2>
          {@render tickets(past, 'Vergangene Veranstaltungen')}
        {/if}
      {/if}
    {/snippet}
  </Load>
</Page>
