<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, intro = '', actions, children }: { title: string; intro?: string; actions?: Snippet; children: Snippet } =
    $props();
</script>

<header class="mb-5 flex flex-wrap items-start justify-between gap-3">
  <div class="min-w-0">
    <h1 class="m-0 text-[2rem] leading-tight font-extrabold break-words md:text-[2.375rem]">{title}</h1>
    {#if intro}<p class="m-0 mt-1 break-words text-muted-foreground hyphens-auto">{intro}</p>{/if}
  </div>
  {@render actions?.()}
</header>
{@render children()}
