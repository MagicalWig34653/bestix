<script lang="ts">
  import { Download, FileText } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatDay, formatMoney, type InvoiceEntry } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Load from '$lib/app/Load.svelte';
  import Longlist from '$lib/app/Longlist.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  const load = () => api<InvoiceEntry[]>(`/invoices?organizer=${app.organizer!.id}`);
  let search = $state('');
  const matching = (all: InvoiceEntry[]) => {
    const wanted = search.trim().toLocaleLowerCase('de');
    return all.filter((i) => `${i.number} ${i.buyer_name} ${i.event}`.toLocaleLowerCase('de').includes(wanted));
  };
  const exported = (kind: 'csv' | 'pdf') => `/api/invoices/export.${kind}?organizer=${app.organizer!.id}`;
</script>

<Page title="Rechnungen" intro="Jede Bestellung mit Preis bekommt eine Rechnung, jeder Storno eine Stornorechnung.">
  <Load {load}>
    {#snippet children(invoices)}
      {#if invoices.length === 0}
        <Card.Root>
          <Card.Content class="flex flex-col items-center gap-2 py-8 text-center">
            <FileText class="text-ink" size={40} aria-hidden="true" />
            <h2 class="m-0 text-lg font-semibold">Noch keine Rechnung</h2>
            <p class="m-0 text-muted-foreground">Die erste entsteht mit der ersten Bestellung, die etwas kostet.</p>
          </Card.Content>
        </Card.Root>
      {:else}
        {#if app.may('payments.manage')}
          <div class="mb-4 flex flex-wrap gap-3">
            <Button variant="outline" class="min-h-11" href={exported('csv')} download>
              <Download size={18} aria-hidden="true" />Liste als CSV
            </Button>
            <Button variant="outline" class="min-h-11" href={exported('pdf')} download>
              <Download size={18} aria-hidden="true" />Liste als PDF
            </Button>
          </div>
        {/if}
        {#if invoices.length > 10}
          <div class="mb-4"><Field id="invoice-search" label="Suchen" help="Name, Rechnungsnummer oder Veranstaltung" autocomplete="off" bind:value={search} /></div>
        {/if}
        {@const rows = matching(invoices)}
            {#snippet row(invoice: InvoiceEntry)}
                <li class="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 first:pt-0 last:pb-0">
                  <div class="min-w-0 flex-1 basis-56">
                    <p class="m-0 font-semibold break-words">{invoice.number} · {invoice.buyer_name}</p>
                    <p class="m-0 text-sm text-muted-foreground break-words">
                      {invoice.kind === 'cancellation' ? `Storno zu ${invoice.cancels} · ` : ''}{formatDay(invoice.issued_at)} · {invoice.event}
                    </p>
                  </div>
                  <b class="whitespace-nowrap tabular-nums">{formatMoney(invoice.total_cents)}</b>
                  <Button variant="outline" class="min-h-11" href="/api/invoices/{invoice.id}/pdf" download aria-label="{invoice.number} als PDF">
                    <Download size={18} aria-hidden="true" />PDF
                  </Button>
                </li>
            {/snippet}
        <Card.Root>
          <Card.Content>
            {#if rows.length}
              <Longlist items={rows} key={(i) => i.id} label="Rechnungen" {row} />
            {:else}
              <p class="m-0 text-muted-foreground">Nichts passt zur Suche.</p>
            {/if}
          </Card.Content>
        </Card.Root>
      {/if}
    {/snippet}
  </Load>
</Page>
