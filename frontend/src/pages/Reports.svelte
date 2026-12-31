<script lang="ts">
  import { CalendarDays, Check, Copy, Plus, SlidersHorizontal, Trash2 } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Label } from '$lib/components/ui/label';
  import Switch from '$lib/components/ui/switch/switch.svelte';
  import { api, formatDay, formatMoney, type CampaignLink, type Report, type Tile } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import { count } from '$lib/report/days';
  import SalesChart from '$lib/report/SalesChart.svelte';
  import Tiles from '$lib/report/Tiles.svelte';

  // Nothing chosen: the service picks the next event and the latest one before it.
  let eventId = $state<number | null>(null);
  let compare = $state<number | null>(null);
  let loader = $state<{ reload: () => Promise<void> }>();

  const load = () => {
    const query = new URLSearchParams({ organizer: String(app.organizer!.id) });
    if (eventId !== null) query.set('event', String(eventId));
    if (compare !== null) query.set('compare', String(compare));
    return api<Report>(`/reports?${query}`);
  };
  async function choose(event: number | null, other: number | null) {
    eventId = event;
    compare = other;
    await tick();
    await loader?.reload();
  }

  const LABELS: Record<Tile, string> = {
    sold: 'Verkaufte Karten',
    remaining: 'Restzeit',
    comparison: 'Gegenüber früher',
    free: 'Freie Plätze',
    open: 'Noch nicht bezahlt',
    paid: 'Bezahlte Bestellungen',
  };
  let tilesOpen = $state(false);
  let tiles = $state<Tile[]>([]);
  async function saveTiles() {
    await api('/reports/tiles', 'PUT', { tiles });
    await loader?.reload();
  }

  let linkOpen = $state(false);
  let linkName = $state('');
  async function createLink(event: number) {
    await api(`/events/${event}/links`, 'POST', { name: linkName });
    await loader?.reload();
  }
  let removeOpen = $state(false);
  let removing = $state<CampaignLink | null>(null);
  async function removeLink() {
    await api(`/links/${removing!.id}`, 'DELETE');
    await loader?.reload();
  }
  let copied = $state(0);
  async function copy(link: CampaignLink, field: HTMLElement) {
    try {
      await navigator.clipboard.writeText(link.url);
      copied = link.id;
    } catch {
      // No clipboard (plain http): mark it, so that only "copy" is left to do.
      getSelection()?.selectAllChildren(field);
    }
  }

  let weeklyError = $state('');
  async function setWeekly(enabled: boolean) {
    weeklyError = '';
    try {
      await api('/reports/weekly', 'PUT', { organizer_id: app.organizer!.id, enabled });
    } catch (e) {
      weeklyError = (e as Error).message;
    }
    await loader?.reload();
  }
  const select = 'pick-list min-h-11 w-full min-w-0 rounded-lg border border-input bg-card px-3 text-foreground';
</script>

<Page title="Auswertungen" intro="Verkaufsstand und Vergleich mit früheren Veranstaltungen.">
  <Load {load} rows={4} bind:this={loader}>
    {#snippet children(report: Report)}
      {#if !report.event}
        <Card.Root>
          <Card.Content class="flex flex-col items-center gap-2 py-8 text-center">
            <CalendarDays class="text-ink" size={40} aria-hidden="true" />
            <h2 class="m-0 text-lg font-semibold">Noch nichts auszuwerten</h2>
            <p class="m-0 text-muted-foreground">Sobald eine Veranstaltung veröffentlicht ist, sehen Sie hier Verkaufsstand und Vergleich.</p>
            <Button href="#/events" class="mt-2 min-h-11">Zu den Veranstaltungen</Button>
          </Card.Content>
        </Card.Root>
      {:else}
        {@const event = report.event}
        {@const through = report.links.reduce((sum, l) => sum + l.tickets, 0)}
        <div class="mb-4 grid gap-3 sm:grid-cols-2">
          <div class="flex min-w-0 flex-col gap-1.5">
            <Label for="report-event">Veranstaltung</Label>
            <select id="report-event" class={select} value={event.id} onchange={(e) => choose(Number(e.currentTarget.value), null)}>
              {#each report.events as e (e.id)}<option value={e.id}>{e.name} · {formatDay(e.starts_at)}{e.past ? ' (vorbei)' : ''}</option>{/each}
            </select>
          </div>
          {#if report.earlier.length}
            <div class="flex min-w-0 flex-col gap-1.5">
              <Label for="report-compare">Vergleichen mit</Label>
              <select id="report-compare" class={select} value={report.comparison?.id ?? 0} onchange={(e) => choose(event.id, Number(e.currentTarget.value))}>
                {#each report.earlier as e (e.id)}<option value={e.id}>{e.name} · {formatDay(e.starts_at)}</option>{/each}
                <option value={0}>ohne Vergleich</option>
              </select>
            </div>
          {/if}
        </div>

        <Tiles {report} />
        <div class="mt-1 mb-3 flex justify-end">
          <Button variant="ghost" class="min-h-11" onclick={() => ((tiles = [...report.tiles]), (tilesOpen = true))}>
            <SlidersHorizontal size={18} aria-hidden="true" />Kacheln anpassen
          </Button>
        </div>

        <div class="flex flex-col gap-4">
          <Card.Root>
            <Card.Content>
              <h2 class="m-0 text-lg font-semibold">Verkauf im Vergleich</h2>
              <p class="m-0 mb-3 text-sm text-muted-foreground">Reservierte und bezahlte Karten, gezählt in Tagen vor der Veranstaltung.</p>
              <SalesChart name={event.name} series={event.series} other={report.comparison} />
            </Card.Content>
          </Card.Root>

          <Card.Root>
            <Card.Content>
              <h2 class="m-0 mb-1 text-lg font-semibold">Frühere Veranstaltungen</h2>
              {#if report.earlier.length === 0}
                <p class="m-0 text-muted-foreground">Davor gab es noch keine veröffentlichte Veranstaltung. Ab der nächsten sehen Sie hier den Vergleich.</p>
              {:else}
                <ul class="m-0 list-none divide-y p-0" aria-label="Frühere Veranstaltungen">
                  {#each report.earlier as e (e.id)}
                    <li class="flex flex-wrap items-center gap-x-4 gap-y-1 py-3 last:pb-0">
                      <div class="min-w-0 flex-1 basis-full sm:basis-48">
                        <p class="m-0 font-semibold break-words">{e.name}</p>
                        <p class="m-0 text-sm text-muted-foreground">{formatDay(e.starts_at)}</p>
                      </div>
                      <dl class="m-0 flex flex-wrap gap-x-8 gap-y-1 text-sm text-muted-foreground">
                        <div>
                          <dt>{event.past ? 'Damals am Ende' : 'Zur gleichen Zeit'}</dt>
                          <dd class="m-0 text-lg font-bold text-foreground tabular-nums">{e.sold_same_time}</dd>
                        </div>
                        <div class="min-w-28">
                          <dt>Insgesamt</dt>
                          <dd class="m-0 text-lg font-bold text-foreground tabular-nums">{e.sold}{e.capacity === null ? '' : ` von ${e.capacity}`}</dd>
                        </div>
                      </dl>
                    </li>
                  {/each}
                </ul>
              {/if}
            </Card.Content>
          </Card.Root>

          <Card.Root>
            <Card.Content>
              <h2 class="m-0 mb-1 text-lg font-semibold">Kampagnen-Links</h2>
              <p class="m-0 mb-2 text-sm text-muted-foreground">
                Ein eigener Link je Aushang, Newsletter oder Anzeige zeigt, wie viele Karten darüber bestellt wurden. Ohne Cookies.
              </p>
              {#if report.links.length}
                <ul class="m-0 list-none divide-y p-0" aria-label="Kampagnen-Links">
                  {#each report.links as link (link.id)}
                    <li class="py-3">
                      <div class="flex flex-wrap items-baseline justify-between gap-x-4">
                        <p class="m-0 font-semibold break-words">{link.name}</p>
                        <p class="m-0 text-sm tabular-nums">
                          <b>{count(link.tickets, 'Karte', 'Karten')}</b> · {count(link.orders, 'Bestellung', 'Bestellungen')}{link.cents === null ? '' : ` · ${formatMoney(link.cents)}`}
                        </p>
                      </div>
                      <p id="link-{link.id}" class="m-0 text-sm break-all text-muted-foreground">{link.url}</p>
                      <div class="mt-2 flex flex-wrap gap-2">
                        <Button variant="outline" class="min-h-11" aria-label="Link „{link.name}“ kopieren" onclick={(e: MouseEvent) => copy(link, (e.currentTarget as HTMLElement).closest('li')!.querySelector(`#link-${link.id}`)!)}>
                          {#if copied === link.id}<Check size={18} aria-hidden="true" />Kopiert{:else}<Copy size={18} aria-hidden="true" />Link kopieren{/if}
                        </Button>
                        {#if report.manage}
                          <Button variant="ghost" class="min-h-11 text-destructive" aria-label="Link „{link.name}“ löschen" onclick={() => ((removing = link), (removeOpen = true))}>
                            <Trash2 size={18} aria-hidden="true" />Löschen
                          </Button>
                        {/if}
                      </div>
                    </li>
                  {/each}
                </ul>
                <p class="m-0 border-t pt-2 text-sm text-muted-foreground">Ohne Link bestellt: {count(event.sold - through, 'Karte', 'Karten')}</p>
              {:else}
                <p class="m-0 text-muted-foreground">Noch kein Link für diese Veranstaltung.</p>
              {/if}
              {#if report.manage && !event.past}
                <Button variant="outline" class="mt-3 min-h-11" onclick={() => ((linkName = ''), (linkOpen = true))}>
                  <Plus size={18} aria-hidden="true" />Neuer Link
                </Button>
              {/if}
            </Card.Content>
          </Card.Root>

          <Card.Root>
            <Card.Content>
              <h2 class="m-0 mb-1 text-lg font-semibold">Wochenbericht</h2>
              <div class="flex min-h-11 items-center gap-3">
                <Switch id="weekly" bind:checked={() => report.weekly.enabled, setWeekly} />
                <Label for="weekly" class="block min-w-0 leading-snug">Montags per E-Mail an <span class="break-all">{app.me!.email}</span></Label>
              </div>
              <p class="m-0 text-sm text-muted-foreground">Die Zahlen zu den kommenden Veranstaltungen, ohne Angaben zu Käufern.</p>
              {#if !report.weekly.configured}
                <Notice kind="warning" class="mt-2"><p class="m-0 text-sm">Der Mailversand ist noch nicht eingerichtet. Bis dahin kommt kein Bericht an.</p></Notice>
              {/if}
              {#if weeklyError}<Notice kind="error" class="mt-2"><p class="m-0 text-sm">{weeklyError}</p></Notice>{/if}
            </Card.Content>
          </Card.Root>
        </div>

        <FormDialog bind:open={tilesOpen} title="Kacheln anpassen" description="Gilt nur für Sie, in der Übersicht und in den Auswertungen." action="Speichern" onsubmit={saveTiles}>
          <fieldset class="m-0 border-0 p-0">
            <legend class="sr-only">Kacheln</legend>
            {#each report.available as tile (tile)}
              <div class="flex min-h-11 items-center gap-3">
                <Checkbox id="tile-{tile}" checked={tiles.includes(tile)} onCheckedChange={(on) => (tiles = on ? [...tiles, tile] : tiles.filter((t) => t !== tile))} />
                <Label for="tile-{tile}">{LABELS[tile]}</Label>
              </div>
            {/each}
          </fieldset>
        </FormDialog>
        <FormDialog bind:open={linkOpen} title="Neuer Link" description="Für {event.name}." action="Link erstellen" onsubmit={() => createLink(event.id)}>
          <Field id="link-name" label="Wofür?" help="Zum Beispiel Newsletter März. Käufer sehen den Namen nicht." autocomplete="off" bind:value={linkName} />
        </FormDialog>
        <FormDialog
          bind:open={removeOpen}
          title="Link „{removing?.name}“ löschen?"
          description="Seine Zählung geht verloren. Die Bestellungen bleiben, und wer die Adresse noch hat, kann weiter bestellen."
          action="Link löschen"
          destructive
          onsubmit={removeLink}
        />
      {/if}
    {/snippet}
  </Load>
</Page>
