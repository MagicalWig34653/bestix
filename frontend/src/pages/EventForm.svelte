<script lang="ts">
  import { tick } from 'svelte';
  import { ArrowLeft, Link, Plus, Trash2 } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import * as Card from '$lib/components/ui/card';
  import { Label } from '$lib/components/ui/label';
  import { api, ApiError, formatPrice, formatStart, parsePrice, type EventDetail, type EventSummary } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Participants from '$lib/app/Participants.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import Unsaved from '$lib/app/Unsaved.svelte';

  import { nextDesign, PAPERS, PUNCHES, type Paper, type Shape } from '$lib/ticket/design';
  import Punch from '$lib/ticket/Punch.svelte';
  import Ticket from '$lib/ticket/Ticket.svelte';

  // A new event (`id` null), a draft to finish, or a published one to read.
  let { id }: { id: number | null } = $props();

  interface Row {
    key: number;
    name: string;
    price: string;
    places: string;
    note: string;
    early: string;
    until: string;
    addOn: boolean;
  }
  let next = 0;
  const row = (name = '', price = '', places = '', note = '', early = '', until = '', addOn = false): Row => ({
    key: next++, name, price, places, note, early, until, addOn,
  });
  const amount = (cents: number) => (cents / 100).toFixed(2).replace('.', ',').replace(',00', '');

  // The number of an event once it exists, so a second try changes it instead of creating another one.
  // svelte-ignore state_referenced_locally
  let saved = $state(id);
  let status = $state<'draft' | 'published'>('draft');
  let past = $state(false);
  let name = $state('');
  let startsAt = $state('');
  let location_ = $state('');
  let paper = $state<Paper>('mint');
  let punch = $state<Shape>('star');
  let rows = $state<Row[]>([row('Teilnahmekarte')]);
  let most = $state('10');
  let endsAt = $state('');
  let address = $state('');
  let summary = $state('');
  let description = $state('');
  let secret = $state(false);
  let shopLink = $state('');
  let copied = $state(false);
  async function copyLink() {
    copied = await navigator.clipboard.writeText(shopLink).then(() => true, () => false);
  }
  // What the shop still misses, shown before and after publishing.
  let warnings = $state<string[]>([]);
  let error = $state('');
  let message = $state('');
  let busy = $state(false);
  let confirmOpen = $state(false);
  /** The ticket type whose name the last save was rejected for, as it was then. */
  let rejected = $state<{ key: number; name: string }>();
  // The ticket types still sharing that name; renaming one takes the marks away.
  const sameName = (r: Row) => r.name.trim().toLowerCase();
  const twins = $derived(rejected ? rows.filter((r) => sameName(r) === rejected!.name) : []);

  function nameError(ticket: Row) {
    if (twins.length < 2 || !twins.includes(ticket)) return '';
    const others = twins.filter((r) => r !== ticket).map((r) => rows.indexOf(r) + 1);
    const subject = others.length === 1 ? `Kartenart ${others[0]} heißt` : `Die Kartenarten ${others.join(' und ')} heißen`;
    return `${subject} ebenfalls „${ticket.name.trim()}“. Bitte geben Sie jeder einen eigenen Namen.`;
  }

  /** Marks the field the service rejected and says so next to the buttons; false for other errors. */
  function reject(e: unknown, outcome: string) {
    const index = /^ticket_types\.(\d+)\.name$/.exec((e as ApiError).field ?? '')?.[1];
    const ticket = index === undefined ? undefined : rows[Number(index)];
    if (!ticket) return false;
    rejected = { key: ticket.key, name: sameName(ticket) };
    error = `${outcome} ${(e as Error).message}`;
    return true;
  }

  async function showRejected() {
    await tick();
    const input = document.getElementById(`ticket-${rejected!.key}-name`);
    input?.focus({ preventScroll: true });
    input?.scrollIntoView({ block: 'center' });
  }

  const editable = $derived(status === 'draft' && app.may('events.manage'));

  // What the inputs were when last read or saved; anything else would be lost on leaving.
  let kept = '';
  const inputs = () =>
    JSON.stringify([name, startsAt, location_, paper, punch, most, endsAt, address, summary, description,
      rows.map((r) => [r.name, r.price, r.places, r.note, r.early, r.until, r.addOn]), secret]);
  const title = $derived(id === null ? 'Neue Veranstaltung' : name || 'Veranstaltung');

  async function load() {
    if (id === null) {
      ({ paper, punch } = nextDesign((await api<EventSummary[]>(`/events?organizer=${app.organizer!.id}`)).length));
      kept = inputs();
      return true;
    }
    const event = await api<EventDetail>(`/events/${id}`);
    status = event.status;
    past = event.past;
    name = event.name;
    startsAt = event.starts_at;
    location_ = event.location;
    paper = event.paper;
    punch = event.punch;
    most = String(event.max_per_order);
    endsAt = event.ends_at;
    address = event.address;
    summary = event.summary;
    description = event.description;
    secret = event.secret;
    shopLink = event.shop_link;
    rows = event.ticket_types.map((t) =>
      row(t.name, amount(t.price_cents), t.capacity?.toString() ?? '', t.description,
        t.early_price_cents === null ? '' : amount(t.early_price_cents), t.early_until, t.add_on),
    );
    kept = inputs();
    // An event that is over sells nothing, so nothing is missing for its shop.
    if (status === 'published' && !past) warnings = await shopWarnings(event.ticket_types.some((t) => t.price_cents > 0));
    return true;
  }

  const shopWarnings = async (paid: boolean) =>
    (await api<{ warnings: string[] }>(`/organizers/${app.organizer!.id}/publish-warnings?paid=${paid}`)).warnings;

  // The field that is still missing something, and what it needs.
  let invalid = $state<{ id: string; text: string }>();
  const problem = (id: string) => (invalid?.id === id ? invalid.text : '');
  function missing(id: string, text: string) {
    invalid = { id, text };
    return new Error(text);
  }
  async function showInvalid() {
    await tick();
    const input = invalid && document.getElementById(invalid.id);
    input?.closest('details')?.setAttribute('open', '');
    input?.focus({ preventScroll: true });
    input?.scrollIntoView({ block: 'center' });
  }

  /** What is sent, or the sentence that says what is missing. */
  function body() {
    const ticket_types = rows.map((r) => {
      const price_cents = parsePrice(r.price);
      if (price_cents === null) throw missing(`ticket-${r.key}-price`, 'Bitte geben Sie jeder Kartenart einen Preis, z. B. 129 oder 129,50.');
      const places = r.places.trim();
      if (places && !/^\d{1,6}$/.test(places)) throw missing(`ticket-${r.key}-places`, 'Bitte geben Sie die Plätze als ganze Zahl an.');
      const early_price_cents = r.early.trim() ? parsePrice(r.early) : null;
      if (r.early.trim() && early_price_cents === null) throw missing(`ticket-${r.key}-early`, 'Bitte geben Sie den Frühbucherpreis als Betrag an, z. B. 99.');
      return {
        name: r.name, price_cents, capacity: places ? Number(places) : null, description: r.note,
        early_price_cents, early_until: r.until, add_on: r.addOn,
      };
    });
    if (!/^\d{1,3}$/.test(most.trim())) throw missing('event-most', 'Bitte geben Sie die Höchstmenge als ganze Zahl an.');
    const max_per_order = Number(most);
    return {
      organizer_id: app.organizer!.id,
      name,
      starts_at: startsAt,
      location: location_,
      paper,
      punch,
      max_per_order,
      summary,
      description,
      ends_at: endsAt,
      address,
      secret,
      ticket_types,
    };
  }

  async function save() {
    const sent = inputs();
    if (saved === null) saved = (await api<{ id: number }>('/events', 'POST', body())).id;
    else await api(`/events/${saved}`, 'PUT', body());
    kept = sent;
  }

  async function saveDraft() {
    if (busy) return;
    busy = true;
    error = message = '';
    rejected = invalid = undefined;
    try {
      await save();
      message = 'Als Entwurf gespeichert.';
      // The date may have moved; if this read fails the page keeps what it knew.
      past = await api<EventDetail>(`/events/${saved}`).then((e) => e.past, () => past);
    } catch (e) {
      if (reject(e, 'Nicht gespeichert.')) await showRejected();
      else {
        error = (e as Error).message;
        await showInvalid();
      }
    } finally {
      busy = false;
    }
  }

  // The dialog closes on a rejected field, and the focus goes there instead of back to the button.
  let toField = false;
  function afterDialog(e: Event) {
    if (!toField) return;
    toField = false;
    e.preventDefault();
    showRejected();
  }

  async function publish() {
    try {
      await save();
    } catch (e) {
      if (!reject(e, 'Nicht veröffentlicht.')) throw e;
      toField = true;
      return;
    }
    await api(`/events/${saved}/publish`, 'POST', {});
    app.flash = [`„${name.trim()}“ ist veröffentlicht.`, ...warnings].join(' ');
    location.hash = '/events';
  }

  function submit(event: Event) {
    event.preventDefault();
    saveDraft();
  }

  async function askPublish() {
    error = message = '';
    rejected = invalid = undefined;
    try {
      const { ticket_types } = body();
      warnings = await shopWarnings(ticket_types.some((t) => t.price_cents > 0));
      confirmOpen = true;
    } catch (e) {
      error = (e as Error).message;
      await showInvalid();
    }
  }
</script>

<Unsaved dirty={() => editable && kept !== '' && inputs() !== kept} />

<a href="#/events" class="mb-2 inline-flex min-h-11 items-center gap-2 font-medium text-ink no-underline">
  <ArrowLeft size={18} aria-hidden="true" />Alle Veranstaltungen
</a>

{#snippet card()}
  <div class="lay-down">
  <Ticket {paper}>
    {#snippet main()}
      <p class="ticket-title m-0">{name.trim() || 'Ihre Veranstaltung'}</p>
      {#if summary.trim()}<p class="m-0 text-sm">{summary.trim()}</p>{/if}
      <p class="m-0 text-sm text-muted-foreground">
        {[formatStart(startsAt), location_.trim()].filter(Boolean).join(' · ') || 'Datum und Ort'}
      </p>
    {/snippet}
    {#snippet stub()}
      {#if past}<b class="print stub-word">Vorbei</b>{:else}<Punch shape={punch} on class="pu-large" />{/if}
    {/snippet}
  </Ticket>
  </div>
{/snippet}

<Page {title} intro={id === null ? 'Name, Datum, Ort und eine Kartenart mit Preis genügen. Alles andere kann warten.' : ''}>
  <Load {load}>
    {#snippet children()}
      {#if past}
        <Notice kind="warning" title="Vorbei" class="mb-4">
          {status === 'published'
            ? 'Diese Veranstaltung wird nicht mehr verkauft und lässt sich nicht ändern.'
            : editable
              ? 'Der Termin liegt in der Vergangenheit. Zum Veröffentlichen wählen Sie ein neues Datum.'
              : 'Der Termin liegt in der Vergangenheit.'}
        </Notice>
      {:else if status === 'published'}
        {#each warnings as warning (warning)}
          <Notice kind="warning" class="mb-4">{warning}</Notice>
        {/each}
        <Notice kind="success" title="Veröffentlicht" class="mb-4">
          Eine veröffentlichte Veranstaltung lässt sich noch nicht ändern.
          {#if secret}Sie ist geheim: Nur wer diesen Link hat, findet sie.{/if}
          <span class="block break-all py-1 text-sm">{shopLink}</span>
          <span class="flex flex-wrap items-center gap-x-4">
            <a class="inline-flex min-h-11 items-center font-medium" href={shopLink}>Im Shop ansehen</a>
            <Button type="button" variant="outline" class="min-h-11" onclick={copyLink}>
              <Link size={18} aria-hidden="true" />Link kopieren
            </Button>
            <span class="text-sm font-medium" role="status">{copied ? 'Link kopiert' : ''}</span>
          </span>
        </Notice>
      {/if}
      {#if status === 'published' && id !== null && app.may('events.manage')}
        <Participants event={id} />
      {/if}
      <div class="grid items-start gap-4 lg:grid-cols-[1.5fr_1fr]">
        <form class="flex min-w-0 flex-col gap-4" onsubmit={submit} novalidate>
          <Card.Root>
            <Card.Content class="flex flex-col gap-4">
              <Field id="event-name" label="Name" autocomplete="off" disabled={!editable} bind:value={name} />
              <div class="grid gap-4 sm:grid-cols-2">
                <Field id="event-start" label="Datum und Uhrzeit" type="datetime-local" disabled={!editable} bind:value={startsAt} />
                <Field id="event-location" label="Ort" autocomplete="off" disabled={!editable} bind:value={location_} />
              </div>
            </Card.Content>
          </Card.Root>
          <!-- A published event cannot be changed; wide screens already show its card in the preview column. -->
          <Card.Root class={editable ? '' : 'lg:hidden'}>
            <Card.Content class="flex flex-col gap-4">
              <h2 class="m-0 text-lg">Ihre Eintrittskarte</h2>
              <!-- Narrow screens have no preview column; the card lies next to its choices here. -->
              <div class="lg:hidden">{@render card()}</div>
              {#if editable}
                <fieldset class="m-0 border-0 p-0">
                  <legend class="mb-2 p-0 text-sm font-semibold">Papier</legend>
                  <div class="paper-row flex gap-2">
                    <span class="paper-frame" style="translate:{Object.keys(PAPERS).indexOf(paper) * 58}px" aria-hidden="true"></span>
                    {#each Object.entries(PAPERS) as [value, label] (value)}
                      <label class="choice" data-paper={value}>
                        <input type="radio" class="sr-only" name="paper" {value} bind:group={paper} />
                        <span class="sr-only">{label}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
                <fieldset class="m-0 border-0 p-0">
                  <legend class="mb-2 p-0 text-sm font-semibold">Lochform</legend>
                  <div class="flex flex-wrap gap-2">
                    {#each Object.entries(PUNCHES) as [value, shape] (value)}
                      <label class="choice">
                        <input type="radio" class="sr-only" name="punch" {value} bind:group={punch} />
                        <Punch shape={value as Shape} on />
                        <span class="sr-only">{shape.label}</span>
                      </label>
                    {/each}
                  </div>
                </fieldset>
                <p class="m-0 text-sm text-muted-foreground">So sehen Käufer die Karten dieser Veranstaltung im Shop. Bezahlte Karten werden in dieser Form gelocht.</p>
              {/if}
            </Card.Content>
          </Card.Root>
          {#each rows as ticket, i (ticket.key)}
            <Card.Root>
              <Card.Content class="flex flex-col gap-3">
                <div class="flex items-center justify-between gap-2">
                  <h2 class="m-0 text-lg font-semibold">{rows.length === 1 ? 'Kartenart' : `Kartenart ${i + 1}`}</h2>
                  {#if editable && rows.length > 1}
                    <Button type="button" variant="ghost" class="min-h-11" onclick={() => (rows = rows.filter((r) => r.key !== ticket.key))}>
                      <Trash2 size={18} aria-hidden="true" />Entfernen
                    </Button>
                  {/if}
                </div>
                <div class="grid gap-4 sm:grid-cols-[2fr_1fr_1fr]">
                  <Field id="ticket-{ticket.key}-name" label="Bezeichnung" autocomplete="off" disabled={!editable} error={nameError(ticket)} bind:value={ticket.name} />
                  <Field id="ticket-{ticket.key}-price" label="Preis in Euro" error={problem(`ticket-${ticket.key}-price`)} inputmode="decimal" autocomplete="off" disabled={!editable} bind:value={ticket.price} />
                  <Field id="ticket-{ticket.key}-places" label="Plätze" error={problem(`ticket-${ticket.key}-places`)} inputmode="numeric" autocomplete="off" placeholder="ohne Grenze" disabled={!editable} bind:value={ticket.places} />
                </div>
                <Field id="ticket-{ticket.key}-note" label="Erklärung zur Kartenart" help="Freiwillig, zum Beispiel: In Ausbildung, mit Nachweis." autocomplete="off" disabled={!editable} bind:value={ticket.note} />
              </Card.Content>
            </Card.Root>
          {/each}
          {#if editable}
          <Button type="button" variant="ghost" class="min-h-11 self-start text-ink" onclick={() => (rows = [...rows, row()])}>
            <Plus size={18} aria-hidden="true" />Weitere Kartenart
          </Button>
          {/if}
          <Card.Root>
            <Card.Content class="flex flex-col gap-4">
              <div>
                <h2 class="m-0 text-lg font-semibold">Für die Veranstaltungsseite</h2>
                <p class="m-0 text-sm text-muted-foreground">Das lesen Käufer im Shop. Alles hier ist freiwillig.</p>
              </div>
              <Field id="event-summary" label="Kurztext" help="Ein Satz unter dem Namen." autocomplete="off" disabled={!editable} bind:value={summary} />
              <div class="flex flex-col gap-1.5">
                <Label for="event-description">Beschreibung</Label>
                <textarea id="event-description" rows="4" maxlength="2000" disabled={!editable} bind:value={description}
                  class="w-full min-w-0 rounded-lg border border-input bg-transparent px-3 py-2 text-base disabled:border-border disabled:bg-muted disabled:text-muted-foreground pointer-fine:md:text-sm"></textarea>
              </div>
              <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <Field id="event-end" label="Ende" type="datetime-local" disabled={!editable} bind:value={endsAt} />
                <Field id="event-address" label="Straße und Hausnummer des Orts" autocomplete="off" disabled={!editable} bind:value={address} />
              </div>
            </Card.Content>
          </Card.Root>
          <details class="rounded-xl border bg-card px-4">
            <summary class="min-h-11 cursor-pointer py-2 font-medium">Weitere Einstellungen</summary>
            <div class="flex flex-col gap-4 pb-4">
              <Field id="event-most" label="Höchstmenge je Bestellung" error={problem('event-most')} inputmode="numeric" autocomplete="off" disabled={!editable} bind:value={most} />
              <label class="flex min-h-11 items-start gap-3 py-1">
                <Checkbox class="mt-0.5" disabled={!editable} bind:checked={secret} />
                <span>
                  <b class="font-medium">Geheime Veranstaltung</b>
                  <span class="block text-sm text-muted-foreground">Steht nicht in der Übersicht des Shops. Nur wer den Link hat, kommt hin.</span>
                </span>
              </label>
              {#each rows as ticket (ticket.key)}
                <fieldset class="m-0 grid min-w-0 grid-cols-1 gap-4 border-0 border-t p-0 pt-3 sm:grid-cols-2">
                  <legend class="float-left w-full p-0 font-medium break-words sm:col-span-2">{ticket.name.trim() || 'Kartenart'}</legend>
                  <Field id="ticket-{ticket.key}-early" label="Für Frühbucher (Euro)" error={problem(`ticket-${ticket.key}-early`)} inputmode="decimal" autocomplete="off" placeholder="keiner" disabled={!editable} bind:value={ticket.early} />
                  <Field id="ticket-{ticket.key}-until" label="Gilt bis einschließlich" type="date" disabled={!editable} bind:value={ticket.until} />
                  <label class="flex min-h-11 items-start gap-3 py-1 sm:col-span-2">
                    <Checkbox class="mt-0.5" disabled={!editable} bind:checked={ticket.addOn} />
                    <span>
                      <b class="font-medium">Zusatz zur Karte</b>
                      <span class="block text-sm text-muted-foreground">Zum Beispiel ein Zusatzvortrag oder Essen: nur zusammen mit einer normalen Karte, je Karte einmal, auch nachträglich.</span>
                    </span>
                  </label>
                </fieldset>
              {/each}
            </div>
          </details>
          {#if editable}
            {#if error}<Notice kind="error">{error}</Notice>{/if}
            {#if message}<Notice kind="success">{message}</Notice>{/if}
            <div class="flex flex-wrap gap-3">
              <Button type="submit" variant="outline" class="min-h-11" disabled={busy} {busy} failed={!!error} done="Gespeichert">Als Entwurf speichern</Button>
              <Button type="button" class="min-h-11" disabled={busy} onclick={askPublish}>Veröffentlichen</Button>
            </div>
          {/if}
        </form>
        <Card.Root class="hidden lg:flex">
          <Card.Content class="flex flex-col gap-3">
            <p class="m-0 text-sm text-muted-foreground">Vorschau</p>
            {@render card()}
            {#each rows as ticket (ticket.key)}
              <div class="flex justify-between gap-3 border-t pt-2">
                <span class="min-w-0 break-words">{ticket.name.trim() || 'Kartenart'}</span>
                <b class="whitespace-nowrap tabular-nums">
                  {parsePrice(ticket.price) === null ? '–' : formatPrice(parsePrice(ticket.price)!)}
                </b>
              </div>
            {/each}
          </Card.Content>
        </Card.Root>
      </div>
    {/snippet}
  </Load>
</Page>

<FormDialog
  bind:open={confirmOpen}
  title="„{name.trim()}“ veröffentlichen?"
  description="Danach ist die Veranstaltung öffentlich und lässt sich noch nicht wieder ändern."
  action="Jetzt veröffentlichen"
  onsubmit={publish}
  onCloseAutoFocus={afterDialog}
>
  {#each warnings as warning (warning)}
    <Notice kind="warning">{warning}</Notice>
  {/each}
</FormDialog>
