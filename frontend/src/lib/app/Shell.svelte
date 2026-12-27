<script lang="ts">
  import { Ellipsis } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import { pages } from './pages';
  import { app } from './state.svelte';
  import { travelMark } from '$lib/motion';

  let { children }: { children: Snippet } = $props();
  let menuOpen = $state(false);

  const visible = $derived(pages.filter((p) => p.open()));
  const current = (route: string) => app.route === route || (route !== '/' && app.route.startsWith(`${route}/`));
  const behindMore = $derived(visible.some((e) => !e.tab && current(e.route)));
  $effect(() => {
    void app.route;
    menuOpen = false;
  });
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (menuOpen = false)} />

{#snippet organizer(id: string)}
  {#if (app.me?.organizers.length ?? 0) > 1}
    <select
      {id}
      aria-label="Veranstalter"
      class="pick-list min-h-11 w-full min-w-0 rounded-lg border border-input bg-card px-2 text-[length:min(0.875rem,16px)] text-foreground"
      value={app.organizer?.id}
      onchange={(e) => {
        const chosen = Number(e.currentTarget.value);
        // Until the question about unsaved input is answered, the choice stays what it was.
        e.currentTarget.value = String(app.organizer?.id);
        app.leave(() => {
          // An open event belongs to the organizer before.
          if (app.route.startsWith('/events/')) location.hash = '/events';
          app.chooseOrganizer(chosen);
        });
      }}
    >
      {#each app.me?.organizers ?? [] as o (o.id)}<option value={o.id}>{o.name}</option>{/each}
    </select>
  {:else if app.organizer}
    <p class="m-0 truncate text-sm text-muted-foreground">{app.organizer.name}</p>
  {/if}
{/snippet}

<div class="min-h-dvh">
  <header class="glass fixed inset-x-2 top-2 z-30 flex min-h-13 items-center gap-2 rounded-2xl px-3 py-1 md:hidden">
    <img src="/icon.svg" alt="" width="28" height="28" />
    <span class="print max-w-[50%] shrink-0 truncate text-[length:min(1.125rem,22px)]">{app.name}</span>
    <span class="ml-auto max-w-44 min-w-0">{@render organizer('organizer-top')}</span>
  </header>

  <nav
    aria-label="Hauptmenü"
    class="glass fixed z-40 max-md:inset-x-2 max-md:bottom-[calc(0.5rem+env(safe-area-inset-bottom))] max-md:rounded-3xl md:top-3 md:bottom-3 md:left-3 md:flex md:w-58 md:flex-col md:overflow-y-auto md:rounded-3xl md:p-3"
  >
    <div class="mb-3 hidden items-center gap-2 px-1 md:flex">
      <img src="/icon.svg" alt="" width="34" height="34" />
      <div class="min-w-0 flex-1">
        <p class="print m-0 text-xl leading-tight break-words">{app.name}</p>
        {@render organizer('organizer-side')}
      </div>
    </div>
    <ul
      id="navigation"
      use:travelMark={{ rise: 'main > div' }}
      class="menu m-0 list-none p-0 md:flex md:flex-col md:gap-1 {menuOpen
        ? 'max-md:flex max-md:max-h-[60dvh] max-md:flex-col max-md:gap-1 max-md:overflow-y-auto max-md:border-b max-md:p-2'
        : 'max-md:hidden'}"
    >
      {#each visible as e (e.route)}
        <li class={e.tab ? 'max-md:hidden' : ''}>
          <a
            href="#{e.route}"
            onclick={() => (menuOpen = false)}
            class="flex min-h-11 items-center gap-3 rounded-xl px-3 font-medium text-foreground no-underline hover:bg-tint aria-[current=page]:font-bold nav-notch"
            aria-current={current(e.route) ? 'page' : undefined}
          >
            <e.icon size={20} aria-hidden="true" />{e.title}
          </a>
        </li>
      {/each}
    </ul>
    <ul class="menu m-0 flex list-none justify-around p-1.5 md:hidden" use:travelMark={{ rise: 'main > div' }}>
      {#each visible.filter((e) => e.tab) as e (e.route)}
        <li class="min-w-0 flex-1">
          <a
            href="#{e.route}"
            onclick={() => (menuOpen = false)}
            class="flex min-h-12 flex-col items-center justify-center gap-0.5 rounded-full text-[length:min(0.75rem,max(12px,3.2vw))] font-semibold text-muted-foreground no-underline aria-[current=page]:text-foreground"
            aria-current={current(e.route) ? 'page' : undefined}
          >
            <e.icon size={22} aria-hidden="true" />{e.title}
          </a>
        </li>
      {/each}
      <li class="min-w-0 flex-1">
        <button
          type="button"
          class="flex min-h-12 w-full flex-col items-center justify-center gap-0.5 rounded-full text-[length:min(0.75rem,max(12px,3.2vw))] font-semibold {behindMore || menuOpen
            ? 'text-foreground'
            : 'text-muted-foreground'}"
          aria-expanded={menuOpen}
          aria-current={behindMore || menuOpen ? 'true' : undefined}
          aria-controls="navigation"
          onclick={() => (menuOpen = !menuOpen)}
        >
          <Ellipsis size={22} aria-hidden="true" />Mehr
        </button>
      </li>
    </ul>
  </nav>

  <!-- The space at the bottom keeps the last line reachable above the floating bar. -->
  <main class="min-w-0 px-4 pt-20 pb-[calc(7rem+env(safe-area-inset-bottom))] md:ml-64 md:p-8">
    <div class="mx-auto max-w-4xl">{@render children()}</div>
  </main>
</div>
