<script lang="ts">
  import { CircleCheck, Download, Link } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatPrice, formatStart } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { pageHeading, type Confirmation } from '$lib/shop/shop.svelte';
  import TicketStack from '$lib/ticket/TicketStack.svelte';
  import Steps from './Steps.svelte';

  let { token, base }: { token: string; base: string } = $props();

  const load = () => api<Confirmation>(`/shop/orders/${token}`);

  let copied = $state(false);
  let link = $state('');
  async function copy() {
    try {
      await navigator.clipboard.writeText(location.href);
      copied = true;
    } catch {
      // Without access to the clipboard the link is shown for copying by hand.
      link = location.href;
    }
  }
  const day = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Europe/Berlin' });
  const iban = (value: string) => value.replace(/(.{4})/g, '$1 ').trim();
</script>

<div class="mx-auto max-w-2xl">
  <Load {load}>
    {#snippet missing()}
      <Notice kind="warning" title="Diese Bestellung gibt es nicht">
        Bitte prüfen Sie, ob der Link vollständig ist.
        <a class="block min-h-11 py-2 font-medium" href="#{base || '/'}">Alle Veranstaltungen ansehen</a>
      </Notice>
    {/snippet}
    {#snippet children(order)}
      <Steps step={3} punch={order.event.punch} />
      {#if order.status === 'expired' || order.status === 'cancelled'}
        <h1 class="sr-only" use:pageHeading={`Bestellung – ${order.organizer.name}`}>Ihre Bestellung</h1>
        <Notice kind="warning" title={order.status === 'expired' ? 'Die Reservierung ist abgelaufen' : 'Diese Bestellung ist storniert'}>
          Die Plätze sind nicht mehr für Sie reserviert. <a class="block min-h-11 py-2 font-medium" href="#{base}/event/{order.event.id}">Zur Veranstaltung</a>
        </Notice>
      {:else}
        <div class="mb-4">
          <TicketStack
            paper={order.event.paper}
            punch={order.event.punch}
            event={order.event.name}
            when={formatStart(order.event.starts_at)}
            paid={order.status === 'paid'}
            items={order.items.map((i) => ({ name: i.name, quantity: i.quantity, price_cents: i.unit_price_cents }))}
          />
        </div>
        <Card.Root>
          <Card.Content class="flex flex-col gap-4">
            <div class="flex items-start gap-3">
              <CircleCheck class="mt-1 shrink-0 text-success" size={32} aria-hidden="true" />
              <div class="min-w-0">
                <h1 class="m-0 text-2xl font-bold outline-none" use:pageHeading={`Bestellung – ${order.organizer.name}`}>
                  {order.status === 'reserved' ? 'Danke, Ihre Plätze sind reserviert' : order.total_cents ? 'Ihre Zahlung ist angekommen' : 'Danke, Sie sind angemeldet'}
                </h1>
                <p class="m-0 text-muted-foreground break-words">Bestellt für {order.email}</p>
              </div>
            </div>
            <div class="border-t pt-3">
              <p class="m-0 font-semibold break-words">{order.event.name}</p>
              <p class="m-0 text-sm text-muted-foreground">{formatStart(order.event.starts_at)} · {order.event.location}</p>
              <!-- Keyed by position: older events may have two ticket types of the same name. -->
              {#each order.items as item, i (i)}
                <div class="mt-1 flex flex-wrap justify-between gap-x-3">
                  <span class="min-w-0 break-words">{item.quantity} × {item.name}</span>
                  <span class="whitespace-nowrap tabular-nums">{formatPrice(item.quantity * item.unit_price_cents)}</span>
                </div>
              {/each}
            </div>
            {#if order.payment}
              <div class="border-t pt-3">
                <h2 class="m-0 mb-2 text-xl font-semibold">
                  Bitte überweisen Sie {formatPrice(order.total_cents)} bis zum {day.format(new Date(order.reserved_until))}
                </h2>
                <div class="flex flex-wrap items-start gap-4">
                  <dl class="m-0 min-w-0 flex-1 basis-60">
                    <dt class="text-sm text-muted-foreground">Empfänger</dt>
                    <dd class="m-0 mb-2 font-semibold break-words">{order.payment.recipient}</dd>
                    <dt class="text-sm text-muted-foreground">IBAN</dt>
                    <dd class="m-0 mb-2 font-semibold break-words tabular-nums">{iban(order.payment.iban)}</dd>
                    {#if order.payment.bic}
                      <dt class="text-sm text-muted-foreground">BIC</dt>
                      <dd class="m-0 mb-2 font-semibold">{order.payment.bic}</dd>
                    {/if}
                    <dt class="text-sm text-muted-foreground">Verwendungszweck</dt>
                    <dd class="m-0 font-semibold break-words">{order.payment.reference}</dd>
                  </dl>
                  {#if order.payment.qr_svg}
                    <figure class="m-0">
                      <img class="size-44 rounded-xl border bg-white p-2" alt="QR-Code mit allen Angaben zur Überweisung"
                        src="data:image/svg+xml;charset=utf-8,{encodeURIComponent(order.payment.qr_svg)}" />
                      <figcaption class="mt-1 max-w-44 text-sm text-muted-foreground">Mit der Banking-App scannen</figcaption>
                    </figure>
                  {/if}
                </div>
              </div>
            {/if}
            <div class="border-t pt-3">
              <h2 class="m-0 mb-1 text-lg font-semibold">So geht es weiter</h2>
              <p class="m-0 break-words">
                {#if order.status === 'reserved'}
                  Sobald das Geld da ist, können Sie Ihre Karten als PDF in Ihrem Konto laden. Geht es nicht rechtzeitig
                  ein, werden die Plätze wieder frei.
                {:else}
                  Ihre Karten liegen als PDF in Ihrem Konto. Per E-Mail werden sie nicht verschickt.
                {/if}
              </p>
              <p class="m-0 mt-2 break-words">
                Für das Konto melden Sie sich mit {order.email} an. Ein Passwort brauchen Sie nicht.
              </p>
              <a class="inline-flex min-h-11 items-center font-medium" href="#{base}/account">Zum Konto</a>
              <p class="m-0 text-sm text-muted-foreground">
                Diese Seite finden Sie über ihren Link wieder, zum Beispiel als Lesezeichen.
              </p>
              {#if link}
                <input class="mt-2 min-h-11 w-full rounded-lg border bg-background px-3" readonly value={link} aria-label="Link zu dieser Seite" onfocus={(e) => e.currentTarget.select()} />
              {/if}
            </div>
            <div class="flex flex-wrap items-center gap-3">
              <Button variant="outline" class="min-h-11" onclick={copy}>
                <Link size={18} aria-hidden="true" />Link kopieren
              </Button>
              <span class="text-sm font-medium" role="status">{copied ? 'Link kopiert' : ''}</span>
            {#if order.has_invoice}
              <Button variant="outline" class="min-h-11" href="/api/shop/orders/{token}/invoice" download>
                <Download size={18} aria-hidden="true" />Rechnung als PDF
              </Button>
            {/if}
            </div>
          </Card.Content>
        </Card.Root>
      {/if}
    {/snippet}
  </Load>
</div>
