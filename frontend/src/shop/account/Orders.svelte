<script lang="ts">
  import { Download, Ticket as TicketIcon } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { formatPrice, formatStart } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import { buyer, type AccountOrder } from '$lib/shop/account.svelte';

  let { base }: { base: string } = $props();

  const load = () => buyer.call<AccountOrder[]>('/orders');
  const day = new Intl.DateTimeFormat('de-DE', { day: 'numeric', month: 'long', year: 'numeric', timeZone: 'Europe/Berlin' });
  const iban = (value: string) => value.replace(/(.{4})/g, '$1 ').trim();
  const ordered = (order: AccountOrder) => `Bestellung Nr. ${order.id} vom ${day.format(new Date(order.created_at))}`;
  const STATUS = { reserved: 'Zahlung offen', paid: 'Bezahlt', expired: 'Abgelaufen', cancelled: 'Storniert' };
</script>

<Load {load}>
  {#snippet children(orders)}
    {@const open = orders.filter((o) => o.payment)}
    {@const billed = orders.filter((o) => o.invoice)}
    {#if orders.length === 0}
      <Card.Root>
        <Card.Content class="flex flex-col items-center gap-2 py-8 text-center">
          <TicketIcon class="text-ink" size={40} aria-hidden="true" />
          <h2 class="m-0 text-lg font-semibold">Noch keine Bestellung</h2>
          <p class="m-0 text-muted-foreground">Was Sie mit {buyer.account?.email} bestellen, steht hier.</p>
          <a class="inline-flex min-h-11 items-center font-medium" href="#{base || '/'}">Veranstaltungen ansehen</a>
        </Card.Content>
      </Card.Root>
    {:else}
      {#if open.length}
        <section class="mb-6" aria-labelledby="open-payments">
          <h2 id="open-payments" class="m-0 mb-2 text-xl font-semibold">Offene Zahlungen</h2>
          <ul class="m-0 flex list-none flex-col gap-3 p-0">
            {#each open as order (order.id)}
              <li>
                <Card.Root>
                  <Card.Content class="flex flex-wrap items-start gap-4">
                    <div class="min-w-0 flex-1 basis-60">
                      <p class="m-0 text-lg font-semibold">{formatPrice(order.total_cents)} bis zum {day.format(new Date(order.reserved_until))}</p>
                      <p class="m-0 break-words text-muted-foreground">{order.event.name}</p>
                      <p class="m-0 mb-2 text-sm text-muted-foreground">{ordered(order)}</p>
                      <dl class="m-0">
                        <dt class="text-sm text-muted-foreground">Empfänger</dt>
                        <dd class="m-0 mb-1 font-semibold break-words">{order.payment!.recipient}</dd>
                        <dt class="text-sm text-muted-foreground">IBAN</dt>
                        <dd class="m-0 mb-1 font-semibold break-words tabular-nums">{iban(order.payment!.iban)}</dd>
                        <dt class="text-sm text-muted-foreground">Verwendungszweck</dt>
                        <dd class="m-0 font-semibold break-words">{order.payment!.reference}</dd>
                      </dl>
                    </div>
                    {#if order.payment!.qr_svg}
                      <figure class="m-0">
                        <img class="size-36 rounded-xl border bg-white p-2" alt="QR-Code mit allen Angaben zur Überweisung"
                          src="data:image/svg+xml;charset=utf-8,{encodeURIComponent(order.payment!.qr_svg)}" />
                        <figcaption class="mt-1 max-w-36 text-sm text-muted-foreground">Mit der Banking-App scannen</figcaption>
                      </figure>
                    {/if}
                  </Card.Content>
                </Card.Root>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
      <section class="mb-6" aria-labelledby="my-orders">
        <h2 id="my-orders" class="m-0 mb-2 text-xl font-semibold">Bestellungen und Karten</h2>
        <ul class="m-0 flex list-none flex-col gap-3 p-0">
          {#each orders as order (order.id)}
            <li>
              <Card.Root>
                <Card.Content class="flex flex-col gap-2">
                  <div class="flex flex-wrap items-baseline justify-between gap-x-3">
                    <h3 class="m-0 min-w-0 text-lg font-semibold break-words">{order.event.name}</h3>
                    <b class="text-sm">{STATUS[order.status]}</b>
                  </div>
                  <p class="m-0 text-sm font-medium">{ordered(order)}</p>
                  <p class="m-0 text-sm text-muted-foreground">
                    {formatStart(order.event.starts_at)} · {order.event.location}{#if order.company}<br />Für {order.company}{/if}
                  </p>
                  {#each order.items as item, i (i)}
                    <div class="flex flex-wrap justify-between gap-x-3">
                      <span class="min-w-0 break-words">{item.quantity} × {item.name}</span>
                      <span class="whitespace-nowrap tabular-nums">{formatPrice(item.quantity * item.unit_price_cents)}</span>
                    </div>
                  {/each}
                  {#if order.invoice}
                    <p class="m-0 text-sm text-muted-foreground">Rechnung {order.invoice}</p>
                  {/if}
                  {#if order.status === 'paid'}
                    <Button variant="outline" class="min-h-11 self-start" href={buyer.file(order.id, 'tickets')} download>
                      <Download size={18} aria-hidden="true" />Karten als PDF
                    </Button>
                  {:else if order.status === 'reserved'}
                    <p class="m-0 text-sm text-muted-foreground">Die Karten gibt es, sobald die Zahlung angekommen ist.</p>
                  {/if}
                </Card.Content>
              </Card.Root>
            </li>
          {/each}
        </ul>
      </section>
      {#if billed.length}
        <section aria-labelledby="my-invoices">
          <h2 id="my-invoices" class="m-0 mb-2 text-xl font-semibold">Rechnungen</h2>
          <Card.Root>
            <Card.Content>
              <ul class="m-0 list-none p-0">
                {#each billed as order (order.id)}
                  <li class="flex flex-wrap items-center justify-between gap-3 border-t py-2 first:border-t-0">
                    <div class="min-w-0 flex-1 basis-48">
                      <p class="m-0 font-semibold break-words">{order.invoice}</p>
                      <p class="m-0 text-sm text-muted-foreground break-words">{order.event.name} · {formatPrice(order.total_cents)}</p>
                      <p class="m-0 text-sm text-muted-foreground">zu {ordered(order)}</p>
                    </div>
                    <div class="flex flex-wrap gap-2">
                      <Button variant="outline" class="min-h-11" href={buyer.file(order.id, 'invoice')} download aria-label="Rechnung {order.invoice} als PDF">
                        <Download size={18} aria-hidden="true" />Rechnung
                      </Button>
                      {#if order.cancellation}
                        <Button variant="outline" class="min-h-11" href={buyer.file(order.id, 'cancellation')} download aria-label="Stornorechnung {order.cancellation} als PDF">
                          <Download size={18} aria-hidden="true" />Stornorechnung
                        </Button>
                      {/if}
                    </div>
                  </li>
                {/each}
              </ul>
            </Card.Content>
          </Card.Root>
        </section>
      {/if}
    {/if}
  {/snippet}
</Load>
