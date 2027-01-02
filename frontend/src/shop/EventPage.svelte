<script lang="ts">
  import { CalendarDays, MapPin, Minus, Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Skeleton } from '$lib/components/ui/skeleton';
  import { api, eventTime, formatDay, formatPrice, formatStart } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { buyer } from '$lib/shop/account.svelte';
  import { cart, chooseEvent, pageHeading, selected, type ShopEvent, type ShopTicket } from '$lib/shop/shop.svelte';

  import Punch from '$lib/ticket/Punch.svelte';
  import Ticket from '$lib/ticket/Ticket.svelte';
  import Steps from './Steps.svelte';
  import TicketSkeleton from '$lib/ticket/TicketSkeleton.svelte';
  import TicketStack from '$lib/ticket/TicketStack.svelte';

  let { id, base }: { id: number; base: string } = $props();

  async function load() {
    const event = await api<ShopEvent>(`/shop/events/${id}?code=${cart.codes[id] ?? ''}`);
    chooseEvent(event.id);
    // Places may have gone since the buyer chose.
    for (const t of event.ticket_types) {
      if (t.remaining !== null) cart.quantities[t.id] = Math.min(cart.quantities[t.id] ?? 0, t.remaining);
    }
    return event;
  }

  const count = () => Object.values(cart.quantities).reduce((a, b) => a + b, 0);
  const room = (event: ShopEvent, t: ShopTicket) =>
    count() < event.max_per_order && (t.remaining === null || (cart.quantities[t.id] ?? 0) < t.remaining);
  const change = (t: ShopTicket, by: number) => (cart.quantities[t.id] = Math.max(0, (cart.quantities[t.id] ?? 0) + by));
  const total = (event: ShopEvent) => selected(event).reduce((sum, t) => sum + t.price_cents * t.quantity, 0);
  const soldOut = (event: ShopEvent) => event.ticket_types.every((t) => t.remaining === 0);

  let screen = $state(0);
  let barHeight = $state(0);
</script>

<svelte:window bind:innerHeight={screen} />

<Load {load}>
  {#snippet shape()}
    <div class="mb-4"><TicketSkeleton hero /></div>
    <div class="grid items-start gap-4 md:grid-cols-[1.25fr_1fr]">
      <Card.Root>
        <Card.Content class="flex flex-col gap-3">
          {#each ['h-6 w-24', 'h-16 w-full', 'h-16 w-full'] as line, n (n)}<Skeleton class="{line} motion-reduce:animate-none" />{/each}
        </Card.Content>
      </Card.Root>
    </div>
  {/snippet}
  {#snippet missing()}
    <Notice kind="warning" title="Diese Veranstaltung gibt es hier nicht">
      Vielleicht ist sie schon vorbei oder der Link ist unvollständig.
      <a class="block min-h-11 py-2 font-medium" href="#{base || '/'}">Alle Veranstaltungen ansehen</a>
    </Notice>
  {/snippet}
  {#snippet children(event)}
    {@const time = eventTime(event.starts_at, event.ends_at)}
    {@const day = new Date(event.starts_at)}
    {#if event.open && !soldOut(event)}<Steps step={1} punch={event.punch} />{/if}
    <Ticket paper={event.paper} class="hero lay-down mb-4">
      {#snippet main()}
        <div class="flex flex-col gap-3">
          <h1 class="m-0 text-3xl leading-none break-words outline-none md:text-5xl" use:pageHeading={`${event.name} – ${event.organizer.name}`}>{event.name}</h1>
          {#if event.summary}<p class="m-0 break-words">{event.summary}</p>{/if}
          <p class="m-0 flex items-start gap-3">
            <CalendarDays class="mt-1 shrink-0" size={20} aria-hidden="true" />
            <span><b class="block">{time.day}</b><span class="text-sm">{time.hours}</span></span>
          </p>
          <div class="flex items-end justify-between gap-3">
            <p class="m-0 flex min-w-0 items-start gap-3">
              <MapPin class="mt-1 shrink-0" size={20} aria-hidden="true" />
              <span class="min-w-0 break-words">
                <b class="block">{event.location}</b>
                {#if event.address}<span class="text-sm">{event.address}</span>{/if}
              </span>
            </p>
            <Punch shape={event.punch} on />
          </div>
        </div>
      {/snippet}
      {#snippet stub()}
        <span class="print text-4xl leading-none md:text-5xl">{day.getDate()}</span>
        <b>{day.toLocaleDateString('de-DE', { month: 'short' })}</b>
        <small>{day.getFullYear()}</small>
      {/snippet}
    </Ticket>
    {#if event.description}<p class="mt-0 mb-2 break-words whitespace-pre-line">{event.description}</p>{/if}
    <p class="mt-0 mb-4 text-sm text-muted-foreground">
      Freie Platzwahl. {buyer.account ? 'Sie sind angemeldet.' : 'Sie brauchen kein Konto.'}
    </p>
    <div class="grid items-start gap-4 md:grid-cols-[1.25fr_1fr]">
      <Card.Root class="min-w-0">
        <Card.Content>
          <h2 class="m-0 mb-2 text-xl">Karten</h2>
          {#if soldOut(event)}
            <Notice kind="warning" title="Ausverkauft">Für diese Veranstaltung sind alle Plätze vergeben.</Notice>
          {:else if !event.open}
            <Notice kind="warning" title="Karten kann man hier noch nicht bestellen">{event.organizer.name} hat die Bestellung noch nicht freigeschaltet.</Notice>
          {/if}
          <ul class="m-0 list-none p-0">
            {#each event.ticket_types as t (t.id)}
              <li class="flex flex-wrap items-center gap-3 border-t py-3 first:border-t-0">
                <div class="min-w-0 flex-1 basis-40">
                  <p class="m-0 font-semibold break-words">{t.name}</p>
                  {#if t.description}<p class="m-0 text-sm text-muted-foreground break-words">{t.description}</p>{/if}
                  {#if t.add_on}<p class="m-0 text-sm text-muted-foreground">Zusatz: nur mit einer normalen Karte, je Karte einmal.</p>{/if}
                  <p class="m-0 text-sm">
                    <b>{formatPrice(t.price_cents)}</b>
                    {#if t.price_cents !== t.regular_cents}
                      <span class="text-muted-foreground">
                        {t.early_until ? `Frühbucher bis ${formatDay(t.early_until)}, danach` : 'Ihr Preis, sonst'}
                        {formatPrice(t.regular_cents)}
                      </span>
                    {/if}
                    <span class="text-muted-foreground">
                      {#if t.remaining === 0}· ausverkauft{:else if t.remaining !== null && t.remaining <= 20}· noch {t.remaining} {t.remaining === 1 ? 'Platz' : 'Plätze'}{/if}
                    </span>
                  </p>
                </div>
                {#if event.open && t.remaining !== 0}
                  <div class="flex shrink-0 items-center gap-1" role="group" aria-label="Anzahl {t.name}">
                    <Button variant="outline" class="size-11 bg-tint" aria-label="Eine {t.name} weniger" disabled={!cart.quantities[t.id]} onclick={() => change(t, -1)}>
                      <Minus size={18} aria-hidden="true" />
                    </Button>
                    <output class="w-9 text-center text-lg font-bold tabular-nums" aria-live="polite">{#key cart.quantities[t.id]}<span class="tick">{cart.quantities[t.id] ?? 0}</span>{/key}</output>
                    <Button variant="outline" class="size-11 bg-tint" aria-label="Eine {t.name} mehr" disabled={!room(event, t)} onclick={() => change(t, 1)}>
                      <Plus size={18} aria-hidden="true" />
                    </Button>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          {#if count() >= event.max_per_order}
            <p class="m-0 mt-2 text-sm text-muted-foreground" role="status">Höchstens {event.max_per_order} {event.max_per_order === 1 ? 'Karte' : 'Karten'} je Bestellung.</p>
          {/if}
        </Card.Content>
      </Card.Root>
      {#if event.open && !soldOut(event)}
        <TicketStack paper={event.paper} punch={event.punch} event={event.name} when={formatStart(event.starts_at)} items={selected(event)} />
      {/if}
    </div>
    {#if event.open && !soldOut(event)}
      <!-- With large text the bar is too tall to stay on the screen; then it ends the page. -->
      <div data-order-bar bind:clientHeight={barHeight}
        class="glass z-30 mx-auto flex max-w-2xl flex-wrap items-center justify-between gap-3 rounded-3xl py-3 pr-3 pl-5 {barHeight > screen / 4 ? 'relative -mx-1 mt-4' : 'fixed inset-x-3 bottom-3 mb-[env(safe-area-inset-bottom)]'}">
        <div class="min-w-0 flex-1 basis-40">
          <p class="print m-0 text-xl leading-tight">{count() ? formatPrice(total(event)) : 'Noch nichts gewählt'}</p>
          <p class="m-0 text-sm text-muted-foreground break-words">
            {count() ? selected(event).map((t) => `${t.quantity} × ${t.name}`).join(', ') : 'Wählen Sie Ihre Karten.'}
          </p>
        </div>
        <Button class="min-h-12 shrink-0 px-7" disabled={count() === 0} onclick={() => (location.hash = `${base}/event/${id}/checkout`)}>Weiter</Button>
      </div>
    {/if}
  {/snippet}
</Load>
