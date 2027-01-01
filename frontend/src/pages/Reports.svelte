<script lang="ts">
  import { CalendarDays, Check, Copy, Eye, Pencil, Plus, SlidersHorizontal, Trash2 } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { Button } from '$lib/components/ui/button';
  import { Skeleton } from '$lib/components/ui/skeleton';
  import * as Card from '$lib/components/ui/card';
  import { Label } from '$lib/components/ui/label';
  import Switch from '$lib/components/ui/switch/switch.svelte';
  import { api, formatDay, formatMoney, type CampaignLink, type Report } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import Unsaved from '$lib/app/Unsaved.svelte';
  import { count } from '$lib/report/days';
  import { eventLabel, LABELS, recall, remember, type Arrangement } from '$lib/report/layout';
  import SalesChart from '$lib/report/SalesChart.svelte';
  import Tiles from '$lib/report/Tiles.svelte';
  import TilesPlaceholder from '$lib/report/TilesPlaceholder.svelte';

  // Nothing chosen: the service picks the next event and the latest one before it.
  let eventId = $state<number | null>(null);
  let compare = $state<number | null>(null);
  let loader = $state<{ reload: () => Promise<void> }>();

  const load = async () => {
    const organizer = app.organizer!.id;
    const query = new URLSearchParams({ organizer: String(organizer) });
    if (eventId !== null) query.set('event', String(eventId));
    if (compare !== null) query.set('compare', String(compare));
    return remember(organizer, await api<Report>(`/reports?${query}`));
  };
  async function choose(event: number | null, other: number | null) {
    eventId = event;
    compare = other;
    await tick();
    await loader?.reload();
  }

  // The tiles while they are being arranged; nothing is kept before "Speichern".
  let draft = $state<Arrangement | null>(null);
  let kept = '';
  let tilesError = $state('');
  let saving = $state(false);
  function arrange(report: Report) {
    draft = { tiles: [...report.tiles], wide: [...report.wide] };
    kept = JSON.stringify(draft);
    tilesError = '';
  }
  const dirty = () => draft !== null && JSON.stringify(draft) !== kept;
  async function saveTiles() {
    saving = true;
    tilesError = '';
    try {
      await api('/reports/tiles', 'PUT', draft);
      await loader?.reload();
      draft = null;
    } catch (e) {
      tilesError = (e as Error).message;
    }
    saving = false;
  }

  let linkOpen = $state(false);
  let linkName = $state('');
  async function createLink(event: number) {
    await api(`/events/${event}/links`, 'POST', { name: linkName });
    await loader?.reload();
  }
  let renameOpen = $state(false);
  let renaming = $state(0);
  async function renameLink() {
    await api(`/links/${renaming}`, 'PUT', { name: linkName });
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
  <Load {load} bind:this={loader}>
    {#snippet shape()}
      {@const last = recall(app.organizer!.id, app.may('orders.view'))}
      {#if last.name !== null}
        <div class="mb-4 grid gap-3 sm:grid-cols-2" aria-hidden="true">
          {#each last.picks as shown, i (i)}
            <div class="flex min-w-0 flex-col gap-1.5">
              <Label>{i === 0 ? 'Veranstaltung' : 'Vergleichen mit'}</Label>
              <!-- The list as last time, unseen, so that it is as high as it will be. -->
              <div class="relative flex" data-skeleton="pick">
                <select class="{select} invisible" tabindex={-1}><option>{shown}</option></select>
                <Skeleton class="absolute inset-0" />
              </div>
            </div>
          {/each}
        </div>
        <TilesPlaceholder tiles={last.tiles} wide={last.wide} />
        <div class="mt-1 mb-3 min-h-11"></div>
        <div data-skeleton="chart"><Skeleton class="h-96 w-full rounded-xl" /></div>
      {/if}
    {/snippet}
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
            <select data-pick id="report-event" class={select} value={event.id} onchange={(e) => choose(Number(e.currentTarget.value), null)}>
              {#each report.events as e (e.id)}<option value={e.id}>{eventLabel(e)}</option>{/each}
            </select>
          </div>
          {#if report.earlier.length}
            <div class="flex min-w-0 flex-col gap-1.5">
              <Label for="report-compare">Vergleichen mit</Label>
              <select data-pick id="report-compare" class={select} value={report.comparison?.id ?? 0} onchange={(e) => choose(event.id, Number(e.currentTarget.value))}>
                {#each report.earlier as e (e.id)}<option value={e.id}>{eventLabel(e)}</option>{/each}
                <option value={0}>ohne Vergleich</option>
              </select>
            </div>
          {/if}
        </div>

        {#if draft}
          {@const hidden = report.available.filter((t) => !draft!.tiles.includes(t))}
          <div class="mb-3 flex flex-col gap-2">
            <p class="m-0 text-sm text-muted-foreground">Am Griff ziehen oder mit den Pfeilen verschieben. Gilt nur für Sie, auch in der Übersicht.</p>
            <div class="flex flex-wrap gap-2">
              <Button class="min-h-11" disabled={saving} onclick={saveTiles}>Speichern</Button>
              <Button variant="outline" class="min-h-11" disabled={saving} onclick={() => (draft = null)}>Abbrechen</Button>
            </div>
            {#if tilesError}<Notice kind="error"><p class="m-0 text-sm">{tilesError}</p></Notice>{/if}
          </div>
          <Tiles {report} {draft} onchange={(next) => (draft = next)} />
          {#if hidden.length}
            <div class="mt-3 flex flex-wrap gap-2">
              {#each hidden as tile (tile)}
                <Button variant="outline" class="min-h-11" onclick={() => (draft = { tiles: [...draft!.tiles, tile], wide: draft!.wide })}>
                  <Eye size={18} aria-hidden="true" />{LABELS[tile]} einblenden
                </Button>
              {/each}
            </div>
          {/if}
          <div class="mb-4"></div>
        {:else}
          <Tiles {report} />
          <div class="mt-1 mb-3 flex justify-end">
            <Button variant="ghost" class="min-h-11" onclick={() => arrange(report)}>
              <SlidersHorizontal size={18} aria-hidden="true" />Kacheln anpassen
            </Button>
          </div>
        {/if}

        <div class="flex flex-col gap-4">
          <Card.Root data-chart>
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
                        <Button variant="outline" class="min-h-11" onclick={(e: MouseEvent) => copy(link, (e.currentTarget as HTMLElement).closest('li')!.querySelector(`#link-${link.id}`)!)}>
                          {#if copied === link.id}<Check size={18} aria-hidden="true" />Kopiert{:else}<Copy size={18} aria-hidden="true" />Link kopieren{/if}<span class="sr-only">: {link.name}</span>
                        </Button>
                        {#if report.manage}
                          <Button variant="ghost" class="min-h-11" aria-label="Link „{link.name}“ umbenennen" onclick={() => ((renaming = link.id), (linkName = link.name), (renameOpen = true))}>
                            <Pencil size={18} aria-hidden="true" />Umbenennen
                          </Button>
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

        <FormDialog bind:open={linkOpen} title="Neuer Link" description="Für {event.name}." action="Link erstellen" onsubmit={() => createLink(event.id)}>
          <Field id="link-name" label="Wofür?" help="Zum Beispiel Newsletter März. Käufer sehen den Namen nicht." autocomplete="off" bind:value={linkName} />
        </FormDialog>
        <FormDialog bind:open={renameOpen} title="Link umbenennen" description="Adresse und Zählung bleiben." action="Speichern" onsubmit={renameLink}>
          <Field id="link-rename" label="Wofür?" help="Käufer sehen den Namen nicht." autocomplete="off" bind:value={linkName} />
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
<Unsaved {dirty} />
