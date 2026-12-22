<script lang="ts">
  import { CalendarDays, ChevronRight, Plus } from '@lucide/svelte';
  import { onDestroy } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatStart, type EventSummary } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  const load = () => api<EventSummary[]>(`/events?organizer=${app.organizer!.id}`);
  const sold = (e: EventSummary) => (e.capacity === null ? `${e.sold} Karten` : `${e.sold} von ${e.capacity} Karten`);
  onDestroy(() => (app.flash = ''));
</script>

<Page title="Veranstaltungen">
  {#snippet actions()}
    {#if app.may('events.manage')}
      <Button href="#/events/new" class="min-h-11"><Plus size={18} aria-hidden="true" />Neue Veranstaltung</Button>
    {/if}
  {/snippet}
  {#if app.flash}<Notice kind="success" class="mb-4">{app.flash}</Notice>{/if}
  <Load {load}>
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
        <Card.Root class="py-0">
          <ul class="m-0 list-none divide-y p-0">
            {#each events as event (event.id)}
              <li>
                <a href="#/events/{event.id}" class="flex min-h-16 items-center gap-3 px-4 py-3 text-foreground no-underline hover:bg-tint">
                  <div class="min-w-0 flex-1">
                    <h2 class="m-0 text-base font-semibold break-words">{event.name}</h2>
                    <p class="m-0 text-sm text-muted-foreground">{formatStart(event.starts_at)} · {event.location}</p>
                    <p class="m-0 text-sm text-muted-foreground tabular-nums">{sold(event)}</p>
                  </div>
                  <span
                    class="rounded-full px-2.5 py-0.5 text-xs font-semibold whitespace-nowrap {event.status === 'published'
                      ? 'bg-tint text-ink'
                      : 'bg-secondary text-foreground'}">{event.status === 'published' ? 'Veröffentlicht' : 'Entwurf'}</span
                  >
                  <ChevronRight class="shrink-0 text-muted-foreground" size={18} aria-hidden="true" />
                </a>
              </li>
            {/each}
          </ul>
        </Card.Root>
      {/if}
    {/snippet}
  </Load>
</Page>
