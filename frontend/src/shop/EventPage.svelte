<script lang="ts">
  import { CalendarDays, MapPin, Minus, Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Skeleton } from '$lib/components/ui/skeleton';
  import { api, eventTime, formatPrice } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { cart, chooseEvent, pageHeading, selected, type ShopEvent, type ShopTicket } from '$lib/shop/shop.svelte';

  let { id, base }: { id: number; base: string } = $props();

  async function load() {
    const event = await api<ShopEvent>(`/shop/events/${id}`);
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
</script>

{#snippet band()}
  <div class="shop-hero relative left-1/2 -mt-4 h-44 w-screen -translate-x-1/2 md:h-56" aria-hidden="true"></div>
{/snippet}

<Load {load}>
  {#snippet shape()}
    {@render band()}
    <div class="relative -mt-24 grid items-start gap-4 md:-mt-28 md:grid-cols-[1fr_1.25fr]">
      {#each [['h-8 w-3/4', 'h-4 w-full', 'h-10 w-1/2', 'h-10 w-2/3', 'h-16 w-full'], ['h-6 w-24', 'h-16 w-full', 'h-16 w-full']] as lines, i (i)}
        <Card.Root>
          <Card.Content class="flex flex-col gap-3">
            {#each lines as line, n (n)}<Skeleton class="{line} motion-reduce:animate-none" />{/each}
          </Card.Content>
        </Card.Root>
      {/each}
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
    {@render band()}
    <div class="relative -mt-24 grid items-start gap-4 md:-mt-28 md:grid-cols-[1fr_1.25fr]">
      <Card.Root class="min-w-0">
        <Card.Content class="flex flex-col gap-3">
          <h1 class="m-0 text-3xl leading-tight font-bold tracking-tight break-words outline-none" use:pageHeading={`${event.name} – ${event.organizer.name}`}>{event.name}</h1>
          {#if event.summary}<p class="m-0 text-muted-foreground break-words">{event.summary}</p>{/if}
          <p class="m-0 flex items-start gap-3">
            <CalendarDays class="mt-1 shrink-0 text-ink" size={20} aria-hidden="true" />
            <span><b class="block">{time.day}</b><span class="text-sm text-muted-foreground">{time.hours}</span></span>
          </p>
          <p class="m-0 flex items-start gap-3">
            <MapPin class="mt-1 shrink-0 text-ink" size={20} aria-hidden="true" />
            <span class="min-w-0 break-words">
              <b class="block">{event.location}</b>
              {#if event.address}<span class="text-sm text-muted-foreground">{event.address}</span>{/if}
            </span>
          </p>
          {#if event.description}<p class="m-0 break-words whitespace-pre-line">{event.description}</p>{/if}
          <p class="m-0 text-sm text-muted-foreground">Freie Platzwahl. Sie brauchen kein Konto.</p>
        </Card.Content>
      </Card.Root>
      <Card.Root class="min-w-0">
        <Card.Content>
          <h2 class="m-0 mb-2 text-xl font-semibold">Karten</h2>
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
                  <p class="m-0 text-sm">
                    <b>{formatPrice(t.price_cents)}</b>
                    <span class="text-muted-foreground">
                      {#if t.remaining === 0}· ausverkauft{:else if t.remaining !== null && t.remaining <= 20}· noch {t.remaining} {t.remaining === 1 ? 'Platz' : 'Plätze'}{/if}
                    </span>
                  </p>
                </div>
                {#if event.open && t.remaining !== 0}
                  <div class="flex shrink-0 items-center gap-1" role="group" aria-label="Anzahl {t.name}">
                    <Button variant="outline" class="size-11 rounded-full" aria-label="Eine {t.name} weniger" disabled={!cart.quantities[t.id]} onclick={() => change(t, -1)}>
                      <Minus size={18} aria-hidden="true" />
                    </Button>
                    <output class="w-9 text-center text-lg font-bold tabular-nums" aria-live="polite">{cart.quantities[t.id] ?? 0}</output>
                    <Button variant="outline" class="size-11 rounded-full" aria-label="Eine {t.name} mehr" disabled={!room(event, t)} onclick={() => change(t, 1)}>
                      <Plus size={18} aria-hidden="true" />
                    </Button>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          {#if count() >= event.max_per_order}
            <p class="m-0 mt-2 text-sm text-muted-foreground" role="status">Höchstens {event.max_per_order} Karten je Bestellung.</p>
          {/if}
        </Card.Content>
      </Card.Root>
    </div>
    {#if event.open && !soldOut(event)}
      <div class="glass fixed inset-x-3 bottom-3 z-30 mx-auto flex max-w-2xl items-center justify-between gap-3 rounded-3xl py-3 pr-3 pl-5 mb-[env(safe-area-inset-bottom)]">
        <div class="min-w-0">
          <p class="m-0 text-xl font-bold tabular-nums">{count() ? formatPrice(total(event)) : 'Noch nichts gewählt'}</p>
          <p class="m-0 text-sm text-muted-foreground break-words">
            {count() ? selected(event).map((t) => `${t.quantity} × ${t.name}`).join(', ') : 'Wählen Sie Ihre Karten.'}
          </p>
        </div>
        <Button class="min-h-12 shrink-0 rounded-full px-7" disabled={count() === 0} onclick={() => (location.hash = `${base}/event/${id}/checkout`)}>Weiter</Button>
      </div>
    {/if}
  {/snippet}
</Load>
