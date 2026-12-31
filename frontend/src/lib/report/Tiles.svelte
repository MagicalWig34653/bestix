<script lang="ts">
  import { formatMoney, formatStart, type Report, type Tile } from '$lib/api';
  import { count, remaining } from './days';

  // The figures of one event, as many of them as this person has chosen.
  let { report }: { report: Report } = $props();
  const event = $derived(report.event!);
  const other = $derived(report.comparison);
  const signed = (n: number) => (n > 0 ? `+${n}` : n < 0 ? `−${-n}` : '±0');

  const tile = (id: Tile): { label: string; value: string; unit?: string; hint: string } => {
    switch (id) {
      case 'sold':
        return {
          label: 'Verkaufte Karten',
          value: String(event.sold),
          unit: event.capacity === null ? '' : `von ${event.capacity}`,
          hint: event.week === null ? 'reserviert oder bezahlt' : `${signed(event.week)} in den letzten 7 Tagen`,
        };
      case 'remaining':
        return { label: 'Restzeit', value: remaining(event.days_left), hint: formatStart(event.starts_at) };
      case 'comparison':
        return other
          ? {
              label: 'Gegenüber früher',
              value: signed(event.sold - other.sold_same_time),
              unit: 'Karten',
              hint: `${other.name} hatte ${event.past ? 'am Ende' : 'zur gleichen Zeit'} ${other.sold_same_time}`,
            }
          : { label: 'Gegenüber früher', value: '–', hint: 'Ohne Vergleich' };
      case 'free':
        return event.capacity === null
          ? { label: 'Freie Plätze', value: 'ohne Grenze', hint: 'Keine Höchstzahl festgelegt' }
          : { label: 'Freie Plätze', value: String(event.capacity - event.sold), hint: `von ${count(event.capacity, 'Platz', 'Plätzen')}` };
      case 'open':
        return { label: 'Noch nicht bezahlt', value: formatMoney(event.money!.open_cents), hint: count(event.money!.open_orders, 'Bestellung', 'Bestellungen') };
      case 'paid':
        return { label: 'Bezahlte Bestellungen', value: formatMoney(event.money!.paid_cents), hint: count(event.money!.paid_orders, 'Bestellung', 'Bestellungen') };
    }
  };
</script>

<!-- At most three in a row, two by two for four: no tile is left alone below a full row. -->
<dl class="m-0 grid gap-3" style="grid-template-columns: repeat(auto-fit, minmax(min(100%, max(10rem, {report.tiles.length === 4 ? 40 : 28}%)), 1fr))" aria-label="Kennzahlen">
  {#each report.tiles as id (id)}
    {@const t = tile(id)}
    <div class="flex min-w-0 flex-col rounded-xl bg-card p-4 shadow-sm ring-1 ring-border" data-tile={id}>
      <dt class="text-sm text-muted-foreground hyphens-auto">{t.label}</dt>
      <dd class="m-0 text-[1.6rem] leading-tight font-bold break-words [font-variant-numeric:proportional-nums]">
        {t.value}{#if t.unit}<span class="ml-1.5 text-sm font-medium text-muted-foreground">{t.unit}</span>{/if}
      </dd>
      <dd class="m-0 mt-1 text-sm break-words text-muted-foreground hyphens-auto">{t.hint}</dd>
    </div>
  {/each}
</dl>
