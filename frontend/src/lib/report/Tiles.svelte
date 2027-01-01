<script lang="ts">
  import { ArrowLeft, ArrowRight, EyeOff, GripVertical, Maximize2, Minimize2 } from '@lucide/svelte';
  import { tick } from 'svelte';
  import { formatMoney, formatStart, type Report, type Tile } from '$lib/api';
  import { Button } from '$lib/components/ui/button';
  import { count, remaining } from './days';
  import { card, columns, LABELS, span, type Arrangement } from './layout';

  // The figures of one event, as this person has arranged them. With `draft` they are being arranged: dragged by
  // the handle or moved with the buttons, sized and hidden.
  let { report, draft = null, onchange }: { report: Report; draft?: Arrangement | null; onchange?: (next: Arrangement) => void } = $props();
  const event = $derived(report.event!);
  const other = $derived(report.comparison);
  const signed = (n: number) => (n > 0 ? `+${n}` : n < 0 ? `−${-n}` : '±0');

  // A right may differ from event to event: only what is available here is drawn.
  const shown = $derived.by(() => {
    const { tiles, wide } = draft ?? report;
    return { tiles: tiles.filter((t) => report.available.includes(t)), wide: wide.filter((t) => report.available.includes(t)) };
  });

  const tile = (id: Tile): { value: string; unit?: string; hint: string } => {
    switch (id) {
      case 'sold':
        return {
          value: String(event.sold),
          unit: event.capacity === null ? '' : `von ${event.capacity}`,
          hint: event.week === null ? 'reserviert oder bezahlt' : `${signed(event.week)} in den letzten 7 Tagen`,
        };
      case 'remaining':
        return { value: remaining(event.days_left), hint: formatStart(event.starts_at) };
      case 'comparison':
        return other
          ? {
              value: signed(event.sold - other.sold_same_time),
              unit: 'Karten',
              hint: `${other.name} hatte ${event.past ? 'am Ende' : 'zur gleichen Zeit'} ${other.sold_same_time}`,
            }
          : { value: '–', hint: 'Ohne Vergleich' };
      case 'free':
        return event.capacity === null
          ? { value: 'ohne Grenze', hint: 'Keine Höchstzahl festgelegt' }
          : { value: String(event.capacity - event.sold), hint: `von ${count(event.capacity, 'Platz', 'Plätzen')}` };
      case 'open':
        return { value: formatMoney(event.money!.open_cents), hint: count(event.money!.open_orders, 'Bestellung', 'Bestellungen') };
      case 'paid':
        return { value: String(event.money!.paid_orders), hint: `zusammen ${formatMoney(event.money!.paid_cents)}` };
    }
  };

  let moved = $state('');
  /** Puts the tile at this place among the others. */
  function put(id: Tile, to: number) {
    const tiles = shown.tiles.filter((t) => t !== id);
    tiles.splice(to, 0, id);
    onchange!({ tiles, wide: shown.wide });
    moved = `${LABELS[id]} steht jetzt an Stelle ${to + 1} von ${tiles.length}.`;
  }

  let list: HTMLElement;
  /** Moving the element takes the focus from its button; the keyboard stays where it was. */
  async function step(id: Tile, by: -1 | 1) {
    const to = shown.tiles.indexOf(id) + by;
    put(id, to);
    await tick();
    const buttons = [...list.querySelectorAll<HTMLButtonElement>(`[data-tile="${id}"] [data-step]`)];
    (buttons.find((b) => b.dataset.step === String(by) && !b.disabled) ?? buttons.find((b) => !b.disabled))?.focus();
  }

  const resize = (id: Tile) =>
    onchange!({ tiles: shown.tiles, wide: shown.wide.includes(id) ? shown.wide.filter((t) => t !== id) : [...shown.wide, id] });
  const hide = (id: Tile) => onchange!({ tiles: shown.tiles.filter((t) => t !== id), wide: shown.wide.filter((t) => t !== id) });

  let dragging = $state<Tile | null>(null);
  // The tile last passed over: it may move under the pointer again, which must not swap back and forth.
  let passed: Tile | null = null;
  function drag(e: PointerEvent) {
    if (!dragging) return;
    // Near the edge the page moves on, as the finger on the handle cannot scroll it.
    if (e.clientY < 80) window.scrollBy(0, -12);
    else if (e.clientY > innerHeight - 110) window.scrollBy(0, 12);
    const under = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-tile]');
    const id = (under && list.contains(under) ? under.dataset.tile : null) as Tile | null;
    if (id === passed) return;
    passed = id;
    if (id && id !== dragging) put(dragging, shown.tiles.indexOf(id));
  }
  const drop = () => ((dragging = null), (passed = null));
</script>

<svelte:window onpointermove={drag} onpointerup={drop} onpointercancel={drop} />

<div class="@container">
  <dl bind:this={list} class="m-0 {columns(shown)}" aria-label="Kennzahlen">
    {#each shown.tiles as id, i (id)}
      {@const t = tile(id)}
      {@const wide = shown.wide.includes(id)}
      <div class="{card} {span(wide)} {dragging === id ? 'outline-3 outline-ink' : ''}" data-tile={id} data-wide={wide ? '' : undefined}>
        <dt class="text-sm text-muted-foreground hyphens-auto">{LABELS[id]}</dt>
        <dd class="m-0 text-[1.35rem] leading-tight font-bold break-words [font-variant-numeric:proportional-nums] @[32rem]:text-[1.6rem]">
          {t.value}{#if t.unit}<span class="ml-1.5 text-sm font-medium text-muted-foreground">{t.unit}</span>{/if}
        </dd>
        <dd class="m-0 mt-1 min-h-[3lh] text-sm @[44rem]:min-h-[2lh] break-words text-muted-foreground hyphens-auto">{t.hint}</dd>
        {#if draft}
          <!-- Out to the edge, so that all five stand in one row where a tile is wide enough. -->
          <dd class="-mx-2 mt-auto mb-0 flex flex-wrap pt-2">
            <Button variant="secondary" size="icon" class="size-11 cursor-grab touch-none" data-drag aria-label="{LABELS[id]} ziehen" title="Ziehen" tabindex={-1} onpointerdown={(e: PointerEvent) => (e.preventDefault(), (dragging = id), (passed = id))}>
              <GripVertical aria-hidden="true" />
            </Button>
            <Button variant="outline" size="icon" class="size-11" data-step="-1" aria-label="{LABELS[id]} nach vorne" title="Nach vorne" disabled={i === 0} onclick={() => step(id, -1)}>
              <ArrowLeft aria-hidden="true" />
            </Button>
            <Button variant="outline" size="icon" class="size-11" data-step="1" aria-label="{LABELS[id]} nach hinten" title="Nach hinten" disabled={i === shown.tiles.length - 1} onclick={() => step(id, 1)}>
              <ArrowRight aria-hidden="true" />
            </Button>
            <Button variant="outline" size="icon" class="size-11" aria-label="{LABELS[id]} {wide ? 'schmaler' : 'breiter'}" title={wide ? 'Schmaler' : 'Breiter'} onclick={() => resize(id)}>
              {#if wide}<Minimize2 aria-hidden="true" />{:else}<Maximize2 aria-hidden="true" />{/if}
            </Button>
            <Button variant="outline" size="icon" class="size-11" aria-label="{LABELS[id]} ausblenden" title="Ausblenden" disabled={shown.tiles.length === 1} onclick={() => hide(id)}>
              <EyeOff aria-hidden="true" />
            </Button>
          </dd>
        {/if}
      </div>
    {/each}
  </dl>
</div>
{#if draft}<p class="sr-only" role="status">{moved}</p>{/if}
