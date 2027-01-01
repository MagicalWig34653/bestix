<script lang="ts">
  import { CircleCheck } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Skeleton } from '$lib/components/ui/skeleton';
  import { api, type Report } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import { remaining } from '$lib/report/days';
  import { recall, remember } from '$lib/report/layout';
  import Tiles from '$lib/report/Tiles.svelte';
  import TilesPlaceholder from '$lib/report/TilesPlaceholder.svelte';

  const load = () => api<{ version: string }>('/status');
  const figures = async () => {
    const organizer = app.organizer!.id;
    return remember(organizer, await api<Report>(`/reports?organizer=${organizer}`));
  };
</script>

{#snippet events()}
  <Card.Root>
    <Card.Content>
      <h2 class="m-0 mb-1 text-lg font-semibold">Veranstaltungen</h2>
      <p class="m-0 text-muted-foreground">Anlegen, veröffentlichen und den Stand ansehen.</p>
      <Button href="#/events" class="mt-4 min-h-11">Zu den Veranstaltungen</Button>
    </Card.Content>
  </Card.Root>
{/snippet}

<Page title="Übersicht" intro="Ihre nächste Veranstaltung und der Zustand des Systems.">
  {#if app.may('events.view')}
    <Load load={figures}>
      {#snippet shape()}
        {@const last = recall(app.organizer!.id, app.may('orders.view'))}
        {#if last.name === null}
          <div class="mb-4">{@render events()}</div>
        {:else}
          <div class="mb-5" aria-hidden="true">
            <!-- The name as last time, unseen: a long one takes the same lines. -->
            <div class="relative mb-3">
              <p class="invisible m-0 text-xl font-bold break-words">{last.name || '\u00a0'}</p>
              <Skeleton class="absolute top-1 bottom-1 left-0 w-48 max-w-full" />
            </div>
            {#if !last.tiles.includes('remaining')}<p class="m-0">&nbsp;</p>{/if}
            <TilesPlaceholder tiles={last.tiles} wide={last.wide} />
            <div class="mt-3 min-h-11"><Skeleton class="h-11 w-44 rounded-full" /></div>
          </div>
        {/if}
      {/snippet}
      {#snippet children(report: Report)}
        {#if report.event}
          <section class="mb-5" aria-label="Zahlen zu {report.event.name}">
            <h2 class="m-0 mb-3 text-xl break-words">{report.event.name}</h2>
            <!-- Said by a tile; here only for who has chosen not to see that one. -->
            {#if !report.tiles.includes('remaining')}<p class="m-0 text-muted-foreground">{remaining(report.event.days_left)}</p>{/if}
            <Tiles {report} />
            <Button href="#/reports" variant="outline" class="mt-3 min-h-11">Alle Auswertungen</Button>
          </section>
        {:else}
          <div class="mb-4">{@render events()}</div>
        {/if}
      {/snippet}
    </Load>
  {/if}
  <Load {load} rows={1} fresh>
    {#snippet children(status, reload)}
      <Card.Root class="mb-4" data-status>
        <Card.Content class="flex flex-wrap items-center gap-3">
          <CircleCheck class="shrink-0 text-success" size={32} aria-hidden="true" />
          <div class="min-w-0 flex-1">
            <h2 class="m-0 text-lg font-semibold">Alles in Ordnung</h2>
            <p class="m-0 text-sm text-muted-foreground">Der Dienst läuft und die Datenbank antwortet.</p>
          </div>
          <Button variant="outline" class="min-h-11" onclick={reload}>Neu prüfen</Button>
        </Card.Content>
      </Card.Root>
      <p class="mt-0 mb-4 text-sm text-muted-foreground">Version {status.version}</p>
    {/snippet}
  </Load>
  {#if app.organizer && !app.may('events.view')}{@render events()}{/if}
</Page>
