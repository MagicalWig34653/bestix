<script lang="ts">
  import type { Point } from '$lib/api';
  import { before } from './days';

  // Places taken over the days before an event: this one solid, an earlier one dashed. Read with the pointer,
  // the arrow keys or as a table.
  let { name, series, other }: { name: string; series: Point[]; other: { name: string; series: Point[] } | null } = $props();

  let width = $state(0);
  const height = 240;
  const pad = { left: 36, right: 14, top: 22, bottom: 8 };
  const inner = $derived(Math.max(0, width - pad.left - pad.right));
  const from = $derived(Math.max(1, series[0].days, other?.series[0].days ?? 0));
  const most = $derived(Math.max(1, ...series.map((p) => p.sold), ...(other?.series.map((p) => p.sold) ?? [])));
  // A round number above the largest value, in four steps.
  const top = $derived.by(() => {
    const magnitude = 10 ** Math.floor(Math.log10(most / 4 || 1));
    const step = [1, 2, 5, 10].map((f) => Math.max(1, f * magnitude)).find((s) => s * 4 >= most)!;
    return step * 4;
  });
  const x = (days: number) => pad.left + ((from - days) / from) * inner;
  const y = (sold: number) => pad.top + (1 - sold / top) * (height - pad.top - pad.bottom);
  const path = (points: Point[]) => points.map((p, i) => `${i ? 'L' : 'M'}${x(p.days).toFixed(1)} ${y(p.sold).toFixed(1)}`).join('');
  const last = $derived(series[series.length - 1]);
  const at = (points: Point[], days: number) => points.find((p) => p.days === days)?.sold;

  let picked = $state<number | null>(null);
  const clamp = (days: number) => Math.min(from, Math.max(0, Math.round(days)));
  function point(e: PointerEvent) {
    const box = (e.currentTarget as SVGElement).getBoundingClientRect();
    picked = clamp(from - ((e.clientX - box.left - pad.left) / inner) * from);
  }
  function key(e: KeyboardEvent) {
    const step = { ArrowLeft: 1, ArrowRight: -1 }[e.key];
    if (e.key === 'Escape') picked = null;
    if (!step) return;
    e.preventDefault();
    picked = clamp((picked ?? last.days) + step);
  }
  // One row a week for the table, and where the curves start and end.
  const rows = $derived(
    [...new Set([from, ...Array.from({ length: Math.floor(from / 7) }, (_, i) => (Math.floor(from / 7) - i) * 7), last.days, 0])]
      .filter((d) => at(series, d) !== undefined || (other && at(other.series, d) !== undefined))
      .sort((a, b) => b - a),
  );
</script>

<div class="mb-2 flex flex-wrap gap-x-5 gap-y-1 text-sm">
  <span class="inline-flex min-w-0 items-center gap-2">
    <svg width="22" height="8" aria-hidden="true" class="shrink-0"><path d="M1 4H21" stroke="var(--accent)" stroke-width="3" stroke-linecap="round" /></svg>
    <span class="break-words">{name}</span>
  </span>
  {#if other}
    <span class="inline-flex min-w-0 items-center gap-2">
      <svg width="22" height="8" aria-hidden="true" class="shrink-0"><path d="M0 4H22" stroke="var(--text-muted)" stroke-width="2" stroke-dasharray="5 4" /></svg>
      <span class="break-words">{other.name}</span>
    </span>
  {/if}
</div>
<div class="relative w-full" bind:clientWidth={width}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <svg
    {width}
    {height}
    class="block touch-pan-y select-none"
    role="img"
    tabindex="0"
    aria-label="Verkaufskurve: {name} steht bei {last.sold} Karten, {before(last.days)}. Alle Werte stehen in der Tabelle darunter."
    onpointermove={point}
    onpointerdown={point}
    onpointerleave={() => (picked = null)}
    onkeydown={key}
    onblur={() => (picked = null)}
  >
    {#each [0, 1, 2, 3, 4] as i (i)}
      <line x1={pad.left} x2={pad.left + inner} y1={y((top / 4) * i)} y2={y((top / 4) * i)} stroke="var(--line)" />
      <text x={pad.left - 6} y={y((top / 4) * i) + 4} text-anchor="end" class="fill-muted-foreground text-xs">{(top / 4) * i}</text>
    {/each}
    {#if last.days > 0}
      <line x1={x(last.days)} x2={x(last.days)} y1={pad.top - 4} y2={height - pad.bottom} stroke="var(--input-line)" />
      <text x={x(last.days)} y={pad.top - 9} text-anchor={x(last.days) > width - 40 ? 'end' : x(last.days) < pad.left + 20 ? 'start' : 'middle'} class="fill-muted-foreground text-xs">heute</text>
    {/if}
    {#if other}<path d={path(other.series)} fill="none" stroke="var(--text-muted)" stroke-width="2" stroke-dasharray="6 5" stroke-linejoin="round" />{/if}
    <path d={path(series)} fill="none" stroke="var(--accent)" stroke-width="3" stroke-linejoin="round" stroke-linecap="round" data-current />
    <circle cx={x(last.days)} cy={y(last.sold)} r="5" fill="var(--accent)" stroke="var(--surface)" stroke-width="2" />
    {#if picked !== null}
      <line x1={x(picked)} x2={x(picked)} y1={pad.top} y2={height - pad.bottom} stroke="var(--text)" />
      {#each [other?.series, series] as points, i (i)}
        {@const value = points && at(points, picked)}
        {#if value !== undefined}<circle cx={x(picked)} cy={y(value)} r="4" fill={i ? 'var(--accent)' : 'var(--text-muted)'} stroke="var(--surface)" stroke-width="2" />{/if}
      {/each}
    {/if}
  </svg>
  {#if picked !== null}
    <div
      class="pointer-events-none absolute top-1 z-10 max-w-[14rem] rounded-lg bg-popover px-3 py-2 text-sm shadow-lg ring-1 ring-border"
      style={x(picked) > width / 2 ? `right: ${width - x(picked) + 10}px` : `left: ${x(picked) + 10}px`}
      role="status"
    >
      <p class="m-0 text-muted-foreground">{before(picked)}</p>
      <p class="m-0 break-words"><b>{at(series, picked) ?? '–'}</b> {name}</p>
      {#if other}<p class="m-0 break-words"><b>{at(other.series, picked) ?? '–'}</b> {other.name}</p>{/if}
    </div>
  {/if}
</div>
<div class="flex flex-wrap justify-between gap-x-3 text-xs break-words text-muted-foreground hyphens-auto" style="padding-left: {pad.left}px">
  <span class="min-w-0">{before(from)}</span><span class="ml-auto min-w-0 text-right">Veranstaltungstag</span>
</div>
<details class="mt-2">
  <summary class="flex min-h-11 cursor-pointer items-center text-sm font-medium text-ink">Als Tabelle ansehen</summary>
  <div class="overflow-x-auto">
    <table class="w-full border-collapse text-sm">
      <thead>
        <tr class="border-b text-left align-bottom">
          <th class="py-1.5 pr-3 font-medium">Zeitpunkt</th>
          <th class="py-1.5 pr-3 text-right font-medium break-words">{name}</th>
          {#if other}<th class="py-1.5 text-right font-medium break-words">{other.name}</th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each rows as days (days)}
          <tr class="border-b last:border-0">
            <th scope="row" class="py-1.5 pr-3 text-left font-normal">{before(days)}</th>
            <td class="py-1.5 pr-3 text-right tabular-nums">{at(series, days) ?? '–'}</td>
            {#if other}<td class="py-1.5 text-right tabular-nums">{at(other.series, days) ?? '–'}</td>{/if}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</details>
