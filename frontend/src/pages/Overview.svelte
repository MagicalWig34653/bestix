<script lang="ts">
  import { CircleCheck } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, type Report } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import { remaining } from '$lib/report/days';
  import Tiles from '$lib/report/Tiles.svelte';

  const load = () => api<{ version: string }>('/status');
  const figures = () => api<Report>(`/reports?organizer=${app.organizer!.id}`);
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
      <Card.Root class="mb-4">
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
