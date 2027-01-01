<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Ellipsis, Euro, Upload, X } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatDay, formatMoney, type Booking, type Imported, type OrderRow, type Payments } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Longlist from '$lib/app/Longlist.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  // Whether this person may read statements for the whole organizer; known once the list is there.
  let canImport = $state(false);
  // Whether buyers hear of their payment by mail.
  let mails = $state(false);
  const load = async () => {
    const data = await api<Payments>(`/payments?organizer=${app.organizer!.id}`);
    canImport = data.can_import;
    mails = data.mails;
    return data;
  };
  let loader = $state<{ reload: () => Promise<void> }>();
  const refresh = async () => loader?.reload();

  // ---- Bank statement ----
  let input = $state<HTMLInputElement>();
  let reading = $state(false);
  let imported = $state<Imported | null>(null);
  let unreadable = $state('');

  const base64 = (file: File) =>
    new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
      reader.onerror = () => reject(new Error('Die Datei ließ sich nicht öffnen.'));
      reader.readAsDataURL(file);
    });

  async function upload() {
    const file = input?.files?.[0];
    if (!file) return;
    reading = true;
    imported = null;
    unreadable = '';
    failed = '';
    done = null;
    try {
      if (file.size > 2 * 1024 * 1024) throw new Error('Die Datei ist größer als 2 MB. Bitte wählen Sie einen kürzeren Zeitraum.');
      imported = await api<Imported>('/statements', 'POST', { organizer_id: app.organizer!.id, content_base64: await base64(file) });
      await refresh();
    } catch (e) {
      unreadable = (e as Error).message;
    } finally {
      reading = false;
      // The same file can be chosen again.
      input!.value = '';
    }
  }

  const bookings = (n: number) => (n === 1 ? '1 Zahlung' : `${n} Zahlungen`);
  const summary = (r: Imported) =>
    [
      [
        `${bookings(r.matched)} zugeordnet`,
        r.review ? `${r.review} neu unter „Bitte prüfen“` : '',
        r.unmatched ? `${r.unmatched} neu ohne passende Bestellung` : '',
      ]
        .filter(Boolean)
        .join(', ') + '.',
      r.duplicates ? `${bookings(r.duplicates)} schon früher gelesen.` : '',
      r.ignored ? `${r.ignored === 1 ? '1 Zeile' : `${r.ignored} Zeilen`} ohne Zahlungseingang übersprungen.` : '',
    ]
      .filter(Boolean)
      .join(' ');

  // ---- Actions on an order ----
  type Action = 'paid' | 'unpaid' | 'cancel' | 'refunded';
  let action = $state<Action>('paid');
  let order = $state<OrderRow | null>(null);
  let confirmOpen = $state(false);
  /** What just happened, with the way back where there is one. */
  let done = $state<{ text: string; undo?: () => void } | null>(null);
  let failed = $state('');

  function ask(what: Action, row: OrderRow) {
    action = what;
    order = row;
    confirmOpen = true;
  }

  const dialog = $derived.by(() => {
    const o = order;
    if (!o) return { title: '', description: '', button: '' };
    const sum = formatMoney(o.total_cents);
    if (action === 'paid')
      return {
        title: `${sum} als bezahlt markieren?`,
        description: `${o.number} von ${o.name}. Die Karten gelten dann als bezahlt: Die Bestellseite zeigt das sofort und locht sie. ${mails ? 'Der Käufer bekommt die E-Mail „Zahlung eingegangen“, sie lässt sich nicht zurückholen.' : 'Es ist kein E-Mail-Versand eingerichtet, geben Sie selbst Bescheid.'} War es ein Irrtum, holen Sie es unter „Bezahlt“ mit „Zahlung zurücknehmen“ zurück.`,
        button: 'Als bezahlt markieren',
      };
    if (action === 'unpaid')
      return {
        title: `Zahlung zu ${o.number} zurücknehmen?`,
        description:
          o.status === 'paid'
            ? `Die Bestellung von ${o.name} ist dann wieder offen, die Karten gelten nicht mehr als bezahlt. Die Plätze bleiben mindestens drei Tage reserviert. Eine Buchung aus dem Kontoauszug steht wieder unter „Bitte prüfen“.`
            : `Nur wenn die Zahlung nicht zu dieser Bestellung gehört: Die Erstattung entfällt, eine Buchung aus dem Kontoauszug steht wieder unter „Bitte prüfen“.`,
        button: 'Zahlung zurücknehmen',
      };
    if (action === 'cancel')
      return {
        title: `${o.number} stornieren?`,
        description: `Die Plätze von ${o.name} werden frei und es entsteht eine Stornorechnung. ${
          o.received_cents > 0 ? `${formatMoney(o.received_cents)} überweisen Sie selbst zurück; bis dahin steht es unter „Erstattung offen“. ` : ''
        }${mails ? 'Der Käufer bekommt die E-Mail „Storno“ mit der Stornorechnung. ' : 'Es ist kein E-Mail-Versand eingerichtet, geben Sie selbst Bescheid. '}Ein Storno lässt sich nicht zurücknehmen.`,
        button: 'Stornieren',
      };
    return {
      title: `${formatMoney(o.due_cents)} als erstattet vermerken?`,
      description: `Nur wenn Sie das Geld schon an ${o.name} überwiesen haben. Bestix überweist nichts.`,
      button: 'Ist erstattet',
    };
  });

  async function run() {
    const o = order!;
    failed = '';
    imported = null;
    await api(`/orders/${o.order_id}/${action}`, 'POST');
    done = {
      paid: { text: `${o.name}: ${formatMoney(o.total_cents)} als bezahlt vermerkt.`, undo: () => undo(o.order_id) },
      unpaid: { text: `Die Zahlung zu ${o.number} ist zurückgenommen.` },
      cancel: { text: `${o.number} ist storniert.${mails ? ' Der Käufer wird per E-Mail benachrichtigt.' : ''}` },
      refunded: { text: `Erstattung an ${o.name} vermerkt.` },
    }[action];
    await refresh();
  }

  async function quick(call: () => Promise<unknown>, text: string, back?: () => void) {
    failed = '';
    done = null;
    imported = null;
    try {
      await call();
      done = { text, undo: back };
    } catch (e) {
      failed = (e as Error).message;
    }
    await refresh();
  }

  const undo = (id: number) => quick(() => api(`/orders/${id}/unpaid`, 'POST'), 'Zurückgenommen, die Bestellung ist wieder offen.');

  // ---- Reminder ----
  let remindOpen = $state(false);
  let reminder = $state<{ to: string; subject: string; body: string } | null>(null);
  let copied = $state(false);

  async function remind(row: OrderRow) {
    failed = '';
    done = null;
    copied = false;
    try {
      reminder = await api(`/orders/${row.order_id}/reminder`);
      order = row;
      remindOpen = true;
    } catch (e) {
      failed = (e as Error).message;
    }
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(`An: ${reminder!.to}\nBetreff: ${reminder!.subject}\n\n${reminder!.body}`);
      copied = true;
    } catch {
      copied = false;
    }
  }

  async function noteReminder() {
    await api(`/orders/${order!.order_id}/reminded`, 'POST');
    done = { text: `Erinnerung an ${order!.name} vermerkt.` };
    await refresh();
  }

  const mailto = $derived(
    reminder ? `mailto:${encodeURIComponent(reminder.to).replace('%40', '@')}?subject=${encodeURIComponent(reminder.subject)}&body=${encodeURIComponent(reminder.body)}` : '',
  );

  // ---- Assigning a booking ----
  let assignOpen = $state(false);
  let booking = $state<Booking | null>(null);
  let chosen = $state(0);
  let typed = $state('');

  function assign(b: Booking) {
    booking = b;
    chosen = b.suggestions[0]?.order_id ?? 0;
    typed = '';
    assignOpen = true;
  }

  async function assignNow() {
    const b = booking!;
    if (!chosen && !typed.trim()) throw new Error('Bitte geben Sie die Rechnungsnummer an.');
    failed = '';
    await api(`/transactions/${b.id}/assign`, 'POST', chosen ? { order_id: chosen } : { number: typed });
    done = {
      text: `${formatMoney(b.amount_cents)} von ${b.payer || 'unbekannt'} zugeordnet.`,
      undo: () => quick(() => api(`/transactions/${b.id}/unassign`, 'POST'), 'Die Zuordnung ist zurückgenommen.'),
    };
    await refresh();
  }

  /** What assigning does with the chosen order, said before it happens. */
  const consequence = $derived.by(() => {
    const told = mails ? ' Der Käufer bekommt dann die E-Mail „Zahlung eingegangen“.' : '';
    const b = booking;
    const picked = b?.suggestions.find((s) => s.order_id === chosen);
    if (!b) return '';
    if (!picked)
      return 'Eine offene Bestellung gilt danach als bezahlt, auch wenn der Betrag nicht reicht; der Fehlbetrag steht dann unter „Bezahlt“. Ist sie schon bezahlt oder storniert, steht das Geld unter „Erstattung offen“.' + told;
    if (picked.status !== 'reserved') return `${picked.number} ist ${statusName[picked.status]}. Das Geld steht danach unter „Erstattung offen“.`;
    const difference = b.amount_cents - picked.total_cents;
    if (difference < 0)
      return `Es fehlen ${formatMoney(-difference)}. Die Bestellung gilt trotzdem als bezahlt; der Fehlbetrag bleibt unter „Bezahlt“ bei ihr stehen.${told && `${told} Die E-Mail nennt den Fehlbetrag nicht.`}`;
    if (difference > 0) return `Die Bestellung gilt danach als bezahlt. ${formatMoney(difference)} zu viel stehen unter „Erstattung offen“.${told}`;
    return 'Die Bestellung gilt danach als bezahlt.' + told;
  });

  // ---- Many entries ----
  let search = $state('');
  const found = (...texts: string[]) => texts.join(' ').toLocaleLowerCase('de').includes(search.trim().toLocaleLowerCase('de'));
  const foundOrders = (rows: OrderRow[]) => rows.filter((o) => found(o.name, o.number, o.event));
  const foundBookings = (rows: Booking[]) => rows.filter((b) => found(b.payer, b.purpose, formatMoney(b.amount_cents)));

  /** The sum beside a list's title; what is missing is never counted as paid. */
  function total(rows: OrderRow[], list: 'open' | 'paid' | 'refunds') {
    const sum = (value: (o: OrderRow) => number) => rows.reduce((all, o) => all + value(o), 0);
    if (list !== 'paid') return formatMoney(sum((o) => (list === 'refunds' ? o.due_cents : o.total_cents)));
    const missing = sum((o) => Math.max(0, o.total_cents - o.received_cents));
    const received = formatMoney(sum((o) => Math.min(o.total_cents, o.received_cents)));
    return missing ? `${received} eingegangen, ${formatMoney(missing)} fehlen` : received;
  }

  const statusName = { reserved: 'offen', paid: 'schon bezahlt', cancelled: 'storniert', expired: 'abgelaufen' };
</script>

<!-- Rare actions of a row wait behind one quiet control, so long lists stay readable. -->
{#snippet more(subject: string, buttons: Snippet)}
  <details class="group/more open:w-full">
    <summary class="flex min-h-11 min-w-11 cursor-pointer list-none items-center gap-2 rounded-lg px-3 font-medium hover:bg-muted [&::-webkit-details-marker]:hidden">
      <Ellipsis size={18} aria-hidden="true" /><span class="sr-only group-open/more:not-sr-only">Weitere Aktionen</span><span class="sr-only"> für {subject}</span>
    </summary>
    <div class="flex flex-wrap gap-2 pt-2">{@render buttons()}</div>
  </details>
{/snippet}

{#snippet bookingRow(b: Booking)}
  <li class="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 first:pt-0 last:pb-0">
    <div class="min-w-0 flex-1 basis-60">
      <p class="m-0 font-semibold break-words"><span class="tabular-nums">{formatMoney(b.amount_cents)}</span> von {b.payer || 'unbekannt'}</p>
      <p class="m-0 text-sm break-words">{b.reason}</p>
      <p class="m-0 text-sm text-muted-foreground break-words">{formatDay(b.booked_on)} · „{b.purpose || 'ohne Verwendungszweck'}“</p>
    </div>
    <div class="flex flex-wrap gap-2">
      <Button variant="outline" class="min-h-11" onclick={() => assign(b)}>Zuordnen</Button>
      <Button
        variant="ghost"
        class="min-h-11"
        onclick={() =>
          quick(
            () => api(`/transactions/${b.id}/dismiss`, 'POST'),
            'Ausgeblendet. Unten unter „Ausgeblendet“ holen Sie es zurück.',
            () => quick(() => api(`/transactions/${b.id}/restore`, 'POST'), 'Zurückgeholt.'),
          )}
      >
        Gehört nicht hierher
      </Button>
    </div>
  </li>
{/snippet}

{#snippet orderRow(o: OrderRow, list: 'open' | 'paid' | 'refunds')}
  <li class="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 first:pt-0 last:pb-0">
    <div class="min-w-0 flex-1 basis-56">
      <p class="m-0 font-semibold break-words">{o.name}</p>
      <p class="m-0 text-sm text-muted-foreground break-words">{o.number} · {o.event}</p>
      <p class="m-0 text-sm text-muted-foreground">
        {#if list === 'open'}
          Reserviert bis {formatDay(o.reserved_until)}{#if o.reminded_at}, erinnert am {formatDay(o.reminded_at)}{/if}
        {:else if list === 'paid'}
          Bezahlt am {formatDay(o.paid_at!)}{#if o.received_cents < o.total_cents}, es fehlen {formatMoney(o.total_cents - o.received_cents)}{/if}
        {:else}
          {o.status === 'paid' ? 'Zu viel bezahlt' : `Bestellung ${statusName[o.status]}`}
        {/if}
      </p>
    </div>
    <b class="whitespace-nowrap tabular-nums">{formatMoney(list === 'refunds' ? o.due_cents : o.total_cents)}</b>
    {#if o.manage}
      <div class="flex w-full flex-wrap gap-2 sm:w-auto">
        {#if list === 'open'}
          <Button variant="outline" class="min-h-11" onclick={() => ask('paid', o)}>Als bezahlt markieren</Button>
          {#snippet rare()}
            <Button variant="outline" class="min-h-11" onclick={() => remind(o)}>Erinnern</Button>
            <Button variant="ghost" class="min-h-11" onclick={() => ask('cancel', o)}>Stornieren</Button>
          {/snippet}
          {@render more(o.name, rare)}
        {:else if list === 'paid'}
          {#snippet rare()}
            <Button variant="outline" class="min-h-11" onclick={() => ask('unpaid', o)}>Zahlung zurücknehmen</Button>
            <Button variant="ghost" class="min-h-11" onclick={() => ask('cancel', o)}>Stornieren</Button>
          {/snippet}
          {@render more(o.name, rare)}
        {:else}
          <Button variant="outline" class="min-h-11" onclick={() => ask('refunded', o)}>Als erstattet vermerken</Button>
          {#if o.status !== 'paid'}
            {#snippet rare()}
              <Button variant="ghost" class="min-h-11" onclick={() => ask('unpaid', o)}>Zahlung zurücknehmen</Button>
            {/snippet}
            {@render more(o.name, rare)}
          {/if}
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

{#snippet section(title: string, all: OrderRow[], list: 'open' | 'paid' | 'refunds')}
  {@const rows = foundOrders(all)}
  <Card.Root>
    <Card.Content>
      <div class="mb-2 flex flex-wrap items-baseline justify-between gap-2">
        <h2 class="m-0 text-lg font-semibold">{title}</h2>
        {#if rows.length}
          <span class="text-sm text-muted-foreground">
            {rows.length === 1 ? '1 Bestellung' : `${rows.length} Bestellungen`} · {total(rows, list)}
          </span>
        {/if}
      </div>
      {#if rows.length}
        {#snippet row(o: OrderRow)}{@render orderRow(o, list)}{/snippet}
        <Longlist items={rows} key={(o) => o.order_id} label={title} {row} />
      {:else}
        <p class="m-0 text-muted-foreground">{all.length ? 'Nichts passt zur Suche.' : list === 'open' ? 'Alle Bestellungen sind bezahlt.' : 'Noch keine.'}</p>
      {/if}
    </Card.Content>
  </Card.Root>
{/snippet}

<Page title="Zahlungen" intro={canImport ? `Kontoauszug hochladen, passende Eingänge werden abgehakt${mails ? ' und die Käufer per E-Mail benachrichtigt' : ''}.` : 'Wer bezahlt hat und wer noch nicht.'}>
  {#snippet actions()}
    {#if canImport}
      <input bind:this={input} type="file" accept=".xml,.csv,.txt,text/csv,text/xml,application/xml" class="sr-only" tabindex="-1" aria-label="Datei mit dem Kontoauszug" onchange={upload} />
      <Button class="min-h-11" disabled={reading} busy={reading} onclick={() => input?.click()}>
        <Upload size={18} aria-hidden="true" />Kontoauszug hochladen
      </Button>
    {/if}
  {/snippet}
  {#if reading}<p class="mt-0 mb-4 font-medium" role="status">Der Kontoauszug wird gelesen …</p>{/if}
  {#if unreadable}<Notice kind="error" title="Kontoauszug nicht gelesen" class="mb-4">{unreadable}</Notice>{/if}
  {#if imported}<Notice kind="success" title="Kontoauszug gelesen" class="mb-4">{summary(imported)}</Notice>{/if}
  <Load bind:this={loader} {load}>
    {#snippet children(data)}
      {@const checks = foundBookings(data.review.filter((b) => b.kind === 'check'))}
      {@const unmatched = foundBookings(data.review.filter((b) => b.kind === 'unmatched'))}
      {@const entries = data.open.length + data.paid.length + data.refunds.length + data.review.length}
      {#if !data.open.length && !data.paid.length && !data.refunds.length && !data.review.length && !data.dismissed.length}
        <Card.Root>
          <Card.Content class="flex flex-col items-center gap-2 py-8 text-center">
            <Euro class="text-ink" size={40} aria-hidden="true" />
            <h2 class="m-0 text-lg font-semibold">Noch keine Zahlungen</h2>
            <p class="m-0 text-muted-foreground">Sobald jemand Karten bestellt, die etwas kosten, steht die Bestellung hier.</p>
          </Card.Content>
        </Card.Root>
      {:else}
        <div class="flex flex-col gap-4">
          {#if entries > 10}<Field id="payments-search" label="Suchen" help="Name, Rechnungsnummer oder Veranstaltung" autocomplete="off" bind:value={search} />{/if}
          {#each [{ title: 'Bitte prüfen', list: checks }, { title: 'Zahlungen ohne passende Bestellung', list: unmatched }] as group (group.title)}
            {#if group.list.length}
              <Card.Root>
                <Card.Content>
                  <h2 class="m-0 mb-2 text-lg font-semibold">{group.title}</h2>
                  <Longlist items={group.list} key={(b) => b.id} label={group.title} row={bookingRow} />
                </Card.Content>
              </Card.Root>
            {/if}
          {/each}
          {#if data.refunds.length}{@render section('Erstattung offen', data.refunds, 'refunds')}{/if}
          {@render section('Noch nicht bezahlt', data.open, 'open')}
          {@render section('Bezahlt', data.paid, 'paid')}
          {#if data.dismissed.length}
            <details class="rounded-xl border bg-card px-4">
              <summary class="min-h-11 cursor-pointer py-2 font-medium">Ausgeblendet ({data.dismissed.length})</summary>
              <ul class="m-0 list-none divide-y p-0 pb-3">
                {#each data.dismissed as b (b.id)}
                  <li class="flex flex-wrap items-center justify-between gap-2 py-2">
                    <span class="min-w-0 break-words">{formatMoney(b.amount_cents)} von {b.payer || 'unbekannt'}, {formatDay(b.booked_on)}</span>
                    <Button variant="outline" class="min-h-11" onclick={() => quick(() => api(`/transactions/${b.id}/restore`, 'POST'), 'Zurückgeholt.')}>Zurückholen</Button>
                  </li>
                {/each}
              </ul>
            </details>
          {/if}
        </div>
      {/if}
    {/snippet}
  </Load>
  <!-- Room to scroll the last buttons out from under the floating message. -->
  {#if failed || done}<div class="h-40" aria-hidden="true"></div>{/if}
</Page>

<!-- Floats over the page: whoever acts far down in a list sees what happened, and the way back, right there. -->
{#if failed || done}
  <div class="fixed inset-x-3 bottom-[calc(6rem+env(safe-area-inset-bottom))] z-40 md:right-6 md:bottom-6 md:left-auto md:w-96">
    <Notice kind={failed ? 'error' : 'success'} class="border shadow-lg">
      <div class="flex items-start gap-2">
        <div class="min-w-0 flex-1">
          <p class="m-0 break-words">{failed || done!.text}</p>
          {#if !failed && done?.undo}
            <Button variant="outline" class="mt-2 min-h-11" onclick={() => done!.undo!()}>Rückgängig</Button>
          {/if}
        </div>
        <Button variant="ghost" size="icon" class="size-11 shrink-0" aria-label="Meldung schließen" onclick={() => ((failed = ''), (done = null))}>
          <X size={20} aria-hidden="true" />
        </Button>
      </div>
    </Notice>
  </div>
{/if}

<FormDialog bind:open={confirmOpen} title={dialog.title} description={dialog.description} action={dialog.button} destructive={action === 'cancel'} onsubmit={run} />

<FormDialog
  bind:open={assignOpen}
  title={booking ? `${formatMoney(booking.amount_cents)} zuordnen` : ''}
  description={consequence}
  action="Zuordnen"
  onsubmit={assignNow}
>
  {#if booking}
    <fieldset class="m-0 flex flex-col gap-2 border-0 p-0">
      <legend class="mb-1 text-sm font-medium">Zu welcher Bestellung?</legend>
      {#each booking.suggestions as s (s.order_id)}
        <label class="flex min-h-11 items-center gap-3 rounded-lg border px-3 py-1">
          <input type="radio" name="order" value={s.order_id} bind:group={chosen} />
          <span class="min-w-0 break-words">
            {s.number} · {s.name}<br />
            <span class="text-sm text-muted-foreground">{formatMoney(s.total_cents)}, {statusName[s.status]}</span>
          </span>
        </label>
      {/each}
      {#if booking.suggestions.length}
        <label class="flex min-h-11 items-center gap-3 rounded-lg border px-3">
          <input type="radio" name="order" value={0} bind:group={chosen} />Eine andere
        </label>
      {/if}
    </fieldset>
    {#if !chosen}
      <Field id="assign-number" label="Rechnungsnummer" autocomplete="off" bind:value={typed} />
    {/if}
  {/if}
</FormDialog>

<FormDialog
  bind:open={remindOpen}
  title="Erinnerung an {order?.name ?? ''}"
  description={mails
    ? 'Diese Erinnerung senden Sie selbst aus Ihrem Mailprogramm und vermerken sie hier. Drei Tage vor Ablauf der Reservierung schickt Bestix außerdem eine eigene.'
    : 'Es ist kein E-Mail-Versand eingerichtet. Senden Sie den Text aus Ihrem Mailprogramm und vermerken Sie ihn hier.'}
  action="Als erinnert vermerken"
  onsubmit={noteReminder}
>
  {#if reminder}
    <div class="rounded-lg border bg-background p-3 text-sm">
      <p class="m-0 break-words"><b>An:</b> {reminder.to}</p>
      <p class="m-0 mb-2 break-words"><b>Betreff:</b> {reminder.subject}</p>
      <p class="m-0 whitespace-pre-line break-words">{reminder.body}</p>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <Button variant="outline" class="min-h-11" href={mailto}>Im Mailprogramm öffnen</Button>
      <Button type="button" variant="outline" class="min-h-11" onclick={copy}>Text kopieren</Button>
      <span class="text-sm font-medium" role="status">{copied ? 'Kopiert' : ''}</span>
    </div>
  {/if}
</FormDialog>
