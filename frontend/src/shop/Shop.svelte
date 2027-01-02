<script lang="ts">
  import { CircleUser } from '@lucide/svelte';
  import { api } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import { app } from '$lib/app/state.svelte';
  import { buyer } from '$lib/shop/account.svelte';
  import { cameThrough, cart, type Front } from '$lib/shop/shop.svelte';
  import AccountPage from './account/AccountPage.svelte';
  import CheckoutPage from './Checkout.svelte';
  import EventPage from './EventPage.svelte';
  import TicketSkeleton from '$lib/ticket/TicketSkeleton.svelte';
  import FrontPage from './Front.svelte';
  import OrderPage from './Order.svelte';

  // On the organizer's own domain the routes start at "/", on the system address at "/shop/<organizer>".
  // A campaign link carries its code behind "?k=".
  const address = $derived(app.route.split('?')[0]);
  const match = $derived(address.match(/^\/shop\/(\d+)(\/.*)?$/));
  const organizerId = $derived(app.shop ?? Number(match?.[1] ?? 0));
  const base = $derived(app.shop ? '' : `/shop/${organizerId}`);
  const path = $derived((app.shop ? address : (match?.[2] ?? '/')) || '/');
  const eventId = $derived(Number(path.match(/^\/event\/(\d+)$/)?.[1] ?? 0));
  const checkoutId = $derived(Number(path.match(/^\/event\/(\d+)\/checkout$/)?.[1] ?? 0));
  const orderToken = $derived(path.match(/^\/order\/([\w-]+)$/)?.[1] ?? '');

  const accountPath = $derived(path === '/account' || path.startsWith('/account/') ? path : '');

  $effect.pre(() => {
    const query = new URLSearchParams(app.route.split('?')[1] ?? '');
    const campaign = query.get('k');
    if (campaign && eventId) cameThrough(eventId, campaign);
    const code = query.get('code');
    if (code && eventId) cart.codes[eventId] = code;
  });

  // Who is signed in is asked first, so every page shows the right prices and name. A failed question leaves a guest.
  const load = async () => {
    await buyer.load(organizerId).catch(() => {});
    return api<Front>(`/shop?organizer=${organizerId}`);
  };

  // With large text the header would cover too much of the screen; then it scrolls away with the page.
  let screen = $state(0);
  let header = $state(0);

  $effect(() => {
    void path;
    window.scrollTo(0, 0);
  });
</script>

<svelte:window bind:innerHeight={screen} />

{#key organizerId}
  <!-- A load error stands alone on the page; it keeps the distance the header and main give everything else. -->
  <div class="has-[>[data-notice]]:mx-auto has-[>[data-notice]]:max-w-xl has-[>[data-notice]]:p-4">
  <Load {load}>
    {#snippet shape()}
      <div class="event-tickets mx-auto flex w-full max-w-5xl flex-col gap-4 px-4 pt-16">
        {#if eventId}<TicketSkeleton hero />{:else}<TicketSkeleton /><TicketSkeleton /><TicketSkeleton />{/if}
      </div>
    {/snippet}
    {#snippet children(front)}
      <div class="overflow-x-clip">
      <header bind:clientHeight={header} class="glass z-20 rounded-none border-x-0 border-t-0 {header > screen / 6 ? 'relative' : 'sticky top-0'}">
        <div class="mx-auto flex max-w-5xl items-center flex-wrap justify-between gap-x-3 px-4 py-2">
          <a href="#{base || '/'}" class="flex min-h-11 min-w-0 flex-1 basis-32 items-center gap-2 text-base font-semibold text-foreground no-underline">
            <span class="grid size-8 shrink-0 place-items-center rounded-lg bg-primary text-primary-foreground" aria-hidden="true">
              {front.organizer.name.slice(0, 1)}
            </span>
            <span class="min-w-0 leading-tight break-words">{front.organizer.name}</span>
          </a>
          <div class="flex flex-wrap items-center gap-x-2 sm:gap-x-4">
            {#if path !== '/'}
              <!-- The short word on a phone leaves the organizer's name its room. -->
              <a href="#{base || '/'}" class="inline-flex min-h-11 items-center text-sm font-medium text-ink">
                <span class="max-sm:hidden">Alle Veranstaltungen</span><span class="sm:hidden">Übersicht</span>
              </a>
            {/if}
            <a href="#{base}/account" class="inline-flex min-h-11 min-w-11 items-center justify-center gap-1.5 text-sm font-medium text-ink" aria-current={accountPath ? 'page' : undefined}>
              <!-- A phone has room for one of the two: the word to sign in, afterwards the symbol. -->
              <CircleUser size={22} aria-hidden="true" class={buyer.account ? '' : 'max-sm:hidden'} />
              <span class={buyer.account ? 'max-sm:sr-only' : ''}>{buyer.account ? 'Mein Konto' : 'Anmelden'}</span>
            </a>
          </div>
        </div>
      </header>
      <main class="mx-auto max-w-5xl px-4 pt-4 pb-36">
        {#key accountPath ? 'account' : path}
          {#if eventId}
            <EventPage id={eventId} {base} />
          {:else if checkoutId}
            <CheckoutPage id={checkoutId} {base} />
          {:else if accountPath}
            <AccountPage path={accountPath} {base} organizer={front.organizer.name} />
          {:else if orderToken}
            <OrderPage token={orderToken} {base} />
          {:else}
            <FrontPage {front} {base} />
          {/if}
        {/key}
      </main>
      <footer class="mx-auto flex max-w-5xl flex-wrap justify-center gap-x-6 px-4 pb-32 text-sm">
        {#if front.organizer.imprint_url}
          <a class="inline-flex min-h-11 items-center" href={front.organizer.imprint_url} target="_blank" rel="noopener">Impressum</a>
        {/if}
        {#if front.organizer.privacy_url}
          <a class="inline-flex min-h-11 items-center" href={front.organizer.privacy_url} target="_blank" rel="noopener">Datenschutz</a>
        {/if}
      </footer>
      </div>
    {/snippet}
  </Load>
  </div>
{/key}
