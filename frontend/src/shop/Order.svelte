<script lang="ts">
  import { CircleCheck, Download } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatPrice, formatStart } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import type { Confirmation } from '$lib/shop/shop.svelte';
  import Steps from './Steps.svelte';

  let { token, base }: { token: string; base: string } = $props();

  const load = () => api<Confirmation>(`/shop/orders/${token}`);
  const day = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Europe/Berlin' });
  const iban = (value: string) => value.replace(/(.{4})/g, '$1 ').trim();
</script>

<div class="mx-auto max-w-2xl">
  <Load {load}>
    {#snippet children(order)}
      <Steps step={3} />
      {#if order.status === 'expired' || order.status === 'cancelled'}
        <Notice kind="warning" title={order.status === 'expired' ? 'Die Reservierung ist abgelaufen' : 'Diese Bestellung ist storniert'}>
          Die Plätze sind nicht mehr für Sie reserviert. <a href="#{base}/event/{order.event.id}">Zur Veranstaltung</a>
        </Notice>
      {:else}
        <Card.Root>
          <Card.Content class="flex flex-col gap-4">
            <div class="flex items-start gap-3">
              <CircleCheck class="mt-1 shrink-0 text-success" size={32} aria-hidden="true" />
              <div class="min-w-0">
                <h1 class="m-0 text-2xl font-bold">
                  {order.status === 'reserved' ? 'Danke, Ihre Plätze sind reserviert' : order.total_cents ? 'Ihre Zahlung ist angekommen' : 'Danke, Sie sind angemeldet'}
                </h1>
                <p class="m-0 text-muted-foreground break-words">Bestellt für {order.email}</p>
              </div>
            </div>
            <div class="border-t pt-3">
              <p class="m-0 font-semibold break-words">{order.event.name}</p>
              <p class="m-0 text-sm text-muted-foreground">{formatStart(order.event.starts_at)} · {order.event.location}</p>
              {#each order.items as item (item.name)}
                <div class="mt-1 flex justify-between gap-3">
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
            <p class="m-0 border-t pt-3 text-sm text-muted-foreground">
              Eine E-Mail wird noch nicht verschickt. Bitte speichern Sie {order.has_invoice ? 'die Rechnung und ' : ''}den Link zu dieser Seite.
            </p>
            {#if order.has_invoice}
              <Button variant="outline" class="min-h-11 self-start" href="/api/shop/orders/{token}/invoice" download>
                <Download size={18} aria-hidden="true" />Rechnung als PDF
              </Button>
            {/if}
          </Card.Content>
        </Card.Root>
      {/if}
    {/snippet}
  </Load>
</div>
