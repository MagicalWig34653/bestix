<script module lang="ts">
  export interface Page {
    width: number;
    height: number;
    items: Item[];
  }
  type Item =
    | { type: 'text'; x: number; y: number; size: number; value: string; font: 'own' | 'regular' | 'bold'; color: string }
    | { type: 'rect'; x: number; y: number; w: number; h: number; color: string }
    | { type: 'line'; x1: number; y1: number; x2: number; y2: number }
    | { type: 'code'; x: number; y: number; size: number; rows: string[] };
</script>

<script lang="ts">
  // The pages the service laid out, drawn with the same fonts as the PDF. Paper stays white in the dark look.
  let { pages, ownFont, label }: { pages: Page[]; ownFont: string; label: string } = $props();

  const modules = (rows: string[]) =>
    rows.flatMap((row, y) => [...row].map((cell, x) => (cell === '1' ? `M${x} ${y}h1v1h-1z` : ''))).join('');
</script>

<div class="flex flex-col gap-3">
  {#each pages as page, number (number)}
    <svg
      viewBox="0 0 {page.width} {page.height}"
      class="mx-auto h-auto w-full rounded-md border border-border bg-white shadow-sm"
      style="max-width: {page.width < 400 ? '20rem' : '34rem'}"
      role="img"
      aria-label="{label}, Seite {number + 1}"
    >
      {#each page.items as item, i (i)}
        {#if item.type === 'text'}
          <text
            x={item.x}
            y={item.y}
            fill={item.color}
            font-size={item.size}
            font-family={item.font === 'own' ? ownFont : 'bx-regular'}
            font-weight={item.font === 'bold' ? 700 : 400}
            style="text-rendering: geometricPrecision; font-kerning: none; font-variant-ligatures: none; white-space: pre">{item.value}</text>
        {:else if item.type === 'rect'}
          <rect x={item.x} y={item.y} width={item.w} height={item.h} fill={item.color} />
        {:else if item.type === 'line'}
          <line x1={item.x1} y1={item.y1} x2={item.x2} y2={item.y2} stroke="#969696" stroke-width="0.6" stroke-dasharray="3 3" />
        {:else}
          <path transform="translate({item.x} {item.y}) scale({item.size / item.rows.length})" d={modules(item.rows)} fill="#000" />
        {/if}
      {/each}
    </svg>
  {/each}
</div>
