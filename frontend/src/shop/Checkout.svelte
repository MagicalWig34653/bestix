<script lang="ts">
  import { ArrowLeft } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Label } from '$lib/components/ui/label';
  import { api, ApiError, formatPrice, formatStart } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { buyer } from '$lib/shop/account.svelte';
  import { campaignFor, cart, chooseEvent, dropTask, emptyCart, pageHeading, prepareTask, selected, task, type ShopEvent } from '$lib/shop/shop.svelte';
  import Input from './Input.svelte';
  import TicketStack from '$lib/ticket/TicketStack.svelte';
  import Steps from './Steps.svelte';

  let { id, base }: { id: number; base: string } = $props();

  async function load() {
    const event = await api<ShopEvent>(`/shop/events/${id}?code=${cart.codes[id] ?? ''}`);
    chooseEvent(event.id);
    // Reloaded or opened directly: the choice comes first.
    if (selected(event).length === 0 || !event.open) location.replace(`#${base}/event/${id}`);
    else prepareTask().catch(() => {});
    fill();
    return event;
  }

  /** What the account knows fills the empty fields; typed input stays. */
  function fill() {
    const account = buyer.account;
    if (!account) return void (cart.companyId = 0);
    cart.name ||= account.name;
    cart.street ||= account.street;
    cart.postalCode ||= account.postal_code;
    cart.city ||= account.city;
  }

  const companies = $derived(buyer.account?.companies.filter((c) => c.role !== 'invited') ?? []);
  const forCompany = $derived(companies.find((c) => c.id === cart.companyId));

  let errors = $state<Record<string, string>>({});
  let failed = $state('');
  let busy = $state(false);

  const total = (event: ShopEvent) => selected(event).reduce((sum, t) => sum + t.price_cents * t.quantity, 0);
  // A company account brings its billing address with it.
  const needsAddress = (event: ShopEvent) =>
    !forCompany && total(event) > 0 && (cart.company || total(event) > event.address_from_cents);

  // More of an add-on than normal tickets in this order: the tickets were bought earlier.
  const boughtEarlier = (event: ShopEvent) => {
    const chosen = selected(event);
    const normals = chosen.filter((t) => !t.add_on).reduce((sum, t) => sum + t.quantity, 0);
    return chosen.some((t) => t.add_on && t.quantity > normals);
  };

  function check(event: ShopEvent) {
    const found: Record<string, string> = {};
    if (!cart.name.trim()) found.name = 'Bitte geben Sie Ihren Namen an.';
    if (!buyer.account && !/^[^\s@]+@[^\s@.]+(\.[^\s@.]+)*\.[^\s@.]{2,}$/.test(cart.email.trim())) found.email = 'Bitte geben Sie eine E-Mail-Adresse an, zum Beispiel name@example.de.';
    if (!forCompany && cart.company && !cart.companyName.trim()) found.company = 'Bitte geben Sie den Namen der Firma an.';
    if (needsAddress(event)) {
      if (!cart.street.trim()) found.street = 'Bitte geben Sie Straße und Hausnummer an.';
      if (!cart.postalCode.trim()) found.postal = 'Bitte geben Sie die Postleitzahl an.';
      if (!cart.city.trim()) found.city = 'Bitte geben Sie den Ort an.';
    }
    errors = found;
    return Object.keys(found).length === 0;
  }

  async function submit(e: SubmitEvent, event: ShopEvent) {
    e.preventDefault();
    if (busy) return;
    failed = '';
    if (!check(event)) {
      const form = e.currentTarget as HTMLFormElement;
      requestAnimationFrame(() => form.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    busy = true;
    try {
      const { challenge, nonce } = await task();
      const address = needsAddress(event);
      const { token } = await api<{ token: string }>('/shop/orders', 'POST', {
        event_id: id,
        items: selected(event).map((t) => ({ ticket_type_id: t.id, quantity: t.quantity })),
        name: cart.name,
        email: cart.email,
        company: !forCompany && cart.company ? cart.companyName : '',
        company_id: forCompany?.id ?? null,
        signed_in: !!buyer.account,
        street: address ? cart.street : '',
        postal_code: address ? cart.postalCode : '',
        city: address ? cart.city : '',
        newsletter: cart.newsletter,
        campaign: campaignFor(id),
        code: cart.codes[id] ?? '',
        earlier_order: boughtEarlier(event) ? cart.earlierOrder : '',
        challenge,
        nonce,
      }, buyer.account?.csrf);
      if (buyer.account) buyer.refresh().catch(() => {});
      dropTask();
      emptyCart();
      location.hash = `${base}/order/${token}`;
    } catch (e) {
      failed = (e as Error).message;
      // The sign-in ended: show what a guest sees before anything is ordered.
      if (e instanceof ApiError && e.status === 401) buyer.refresh().catch(() => {});
      // Anything but a mistake in the form may have used the task up.
      if (!(e instanceof ApiError) || failed.includes('Sicherheitsprüfung')) dropTask();
    } finally {
      busy = false;
    }
  }
</script>

<Load {load}>
  {#snippet missing()}
    <Notice kind="warning" title="Diese Veranstaltung gibt es hier nicht">
      Vielleicht ist sie schon vorbei oder der Link ist unvollständig.
      <a class="block min-h-11 py-2 font-medium" href="#{base || '/'}">Alle Veranstaltungen ansehen</a>
    </Notice>
  {/snippet}
  {#snippet children(event)}
    <a href="#{base}/event/{id}" class="mb-1 inline-flex min-h-11 items-center gap-2 font-medium text-ink no-underline">
      <ArrowLeft size={18} aria-hidden="true" />Auswahl ändern
    </a>
    <Steps step={2} punch={event.punch} />
    <form class="grid items-start gap-4 md:grid-cols-[1.4fr_1fr]" onsubmit={(e) => submit(e, event)} oninput={() => Object.keys(errors).length && check(event)} novalidate>
      <Card.Root class="min-w-0 md:row-start-1">
        <Card.Content class="flex flex-col gap-4">
          <h1 class="m-0 text-xl font-semibold outline-none" use:pageHeading={`Ihre Angaben – ${event.organizer.name}`}>Ihre Angaben</h1>
          {#if buyer.account}
            <p class="m-0 break-words">Angemeldet als <b>{buyer.account.email}</b></p>
          {:else}
            <p class="m-0 text-sm text-muted-foreground">
              Sie haben ein Konto? <a href="#{base}/account">Anmelden</a>. Bestellen geht auch ohne.
            </p>
          {/if}
          {#if companies.length}
            <div class="flex flex-col gap-1.5">
              <Label for="buyer-for">Für wen bestellen Sie?</Label>
              <select id="buyer-for" class="pick-list min-h-11 rounded-lg border border-input bg-card px-3 text-foreground" bind:value={cart.companyId}>
                <option value={0}>Für mich</option>
                {#each companies as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
              </select>
            </div>
          {/if}
          {#if forCompany}
            <p class="m-0 text-sm text-muted-foreground break-words">
              Die Rechnung geht an {forCompany.name}, {forCompany.street}, {forCompany.postal_code} {forCompany.city}.
            </p>
          {/if}
          <Input id="buyer-name" label="Name" autocomplete="name" error={errors.name} bind:value={cart.name} />
          {#if !buyer.account}
            <Input id="buyer-email" label="E-Mail" type="email" autocomplete="email" error={errors.email} bind:value={cart.email} />
          {/if}
          {#if boughtEarlier(event)}
            <p class="m-0 text-sm text-muted-foreground">
              Zusätze gibt es zu einer Karte. Haben Sie die Karte schon früher gekauft, {buyer.account
                ? 'erkennen wir sie an Ihrem Konto.'
                : 'fügen Sie den Link jener Bestellung ein und nehmen Sie dieselbe E-Mail-Adresse.'}
            </p>
            {#if !buyer.account}
              <Input id="buyer-earlier" label="Link Ihrer früheren Bestellung" autocomplete="off" bind:value={cart.earlierOrder} />
            {/if}
          {/if}
          {#if !forCompany}
            <label class="flex min-h-11 items-center gap-3">
              <Checkbox bind:checked={cart.company} />
              <span>Ich bestelle als Firma</span>
            </label>
          {/if}
          {#if !forCompany && cart.company}
            <Input id="buyer-company" label="Firma" autocomplete="organization" error={errors.company} bind:value={cart.companyName} />
          {/if}
          {#if needsAddress(event)}
            <p class="m-0 text-sm text-muted-foreground">Für die Rechnung brauchen wir Ihre Anschrift.</p>
            <Input id="buyer-street" label="Straße und Hausnummer" autocomplete="street-address" error={errors.street} bind:value={cart.street} />
            <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)] gap-3">
              <Input id="buyer-postal" label="Postleitzahl" autocomplete="postal-code" error={errors.postal} bind:value={cart.postalCode} />
              <Input id="buyer-city" label="Ort" autocomplete="address-level2" error={errors.city} bind:value={cart.city} />
            </div>
          {/if}
          <label class="flex min-h-11 items-center gap-3">
            <Checkbox bind:checked={cart.newsletter} />
            <span>Ich möchte Neuigkeiten von {event.organizer.name} per E-Mail erhalten.</span>
          </label>
        </Card.Content>
      </Card.Root>
      <div class="flex min-w-0 flex-col gap-4 md:col-start-2 md:row-span-2 md:row-start-1">
        <div class="max-md:hidden">
          <TicketStack paper={event.paper} punch={event.punch} event={event.name} when={formatStart(event.starts_at)} buyer={cart.name} items={selected(event)} />
        </div>
        <Card.Root>
          <Card.Content class="flex flex-col gap-2">
            <h2 class="m-0 text-xl font-semibold">Ihre Bestellung</h2>
            <p class="m-0 font-semibold break-words">{event.name}</p>
            <p class="m-0 text-sm text-muted-foreground">{formatStart(event.starts_at)} · {event.location}</p>
            {#each selected(event) as t (t.id)}
              <div class="flex flex-wrap justify-between gap-x-3 border-t pt-2">
                <span class="min-w-0 break-words">{t.quantity} × {t.name}</span>
                <span class="whitespace-nowrap tabular-nums">{formatPrice(t.price_cents * t.quantity)}</span>
              </div>
            {/each}
            <div class="flex flex-wrap justify-between gap-x-3 border-t pt-2 text-lg font-bold">
              <span>Gesamt</span>
              <span class="tabular-nums">{formatPrice(total(event))}</span>
            </div>
            {#if total(event) > 0}
              <p class="m-0 text-sm text-muted-foreground">Sie zahlen per Überweisung. Preise inklusive Mehrwertsteuer.</p>
            {/if}
          </Card.Content>
        </Card.Root>
      </div>
      <div class="flex min-w-0 flex-col gap-3 md:col-start-1 md:row-start-2">
        {#if failed}<Notice kind="error" title="Noch nicht bestellt">{failed}</Notice>{/if}
        <Button type="submit" class="min-h-12 w-full text-base" disabled={busy} {busy} failed={!!failed}>
          {busy ? 'Wird geprüft …' : total(event) > 0 ? 'Zahlungspflichtig bestellen' : 'Verbindlich anmelden'}
        </Button>
      </div>
    </form>
  {/snippet}
</Load>
