<script lang="ts">
  import { Bot, CircleUser, House, Menu, Settings, UserRound, UsersRound, X } from '@lucide/svelte';
  import type { Snippet } from 'svelte';
  import { app } from './state.svelte';

  let { children }: { children: Snippet } = $props();
  let menuOpen = $state(false);

  const entries = [
    { route: '/', title: 'Übersicht', icon: House, right: null },
    { route: '/people', title: 'Personen', icon: UserRound, right: 'users.manage' },
    { route: '/groups', title: 'Gruppen', icon: UsersRound, right: 'users.manage' },
    { route: '/assistant', title: 'Assistent', icon: Bot, right: null },
    { route: '/settings', title: 'Einstellungen', icon: Settings, right: 'settings.manage' },
    { route: '/account', title: 'Mein Konto', icon: CircleUser, right: null },
  ];
  const visible = $derived(entries.filter((e) => e.right === null || app.can(e.right)));
  $effect(() => {
    void app.route;
    menuOpen = false;
  });
</script>

<div class="min-h-dvh md:flex">
  <header class="flex items-center justify-between border-b bg-card px-4 py-2 md:hidden">
    <span class="flex min-w-0 items-center gap-2 font-semibold"
      ><img src="/icon.svg" alt="" width="24" height="24" /><span class="truncate">{app.name}</span></span
    >
    <button
      type="button"
      class="flex min-h-11 min-w-11 items-center justify-center rounded-md border"
      aria-expanded={menuOpen}
      aria-controls="navigation"
      aria-label="Menü"
      onclick={() => (menuOpen = !menuOpen)}
    >
      {#if menuOpen}<X size={20} aria-hidden="true" />{:else}<Menu size={20} aria-hidden="true" />{/if}
    </button>
  </header>
  <nav
    id="navigation"
    aria-label="Hauptmenü"
    class="border-b bg-card p-3 md:block md:w-60 md:shrink-0 md:border-r md:border-b-0 {menuOpen ? 'block' : 'hidden'}"
  >
    <p class="m-0 mb-4 hidden items-center gap-2 px-2 font-semibold md:flex">
      <img src="/icon.svg" alt="" width="28" height="28" /><span class="min-w-0 break-words">{app.name}</span>
    </p>
    <ul class="m-0 flex list-none flex-col gap-1 p-0">
      {#each visible as e (e.route)}
        <li>
          <a
            href="#{e.route}"
            onclick={() => (menuOpen = false)}
            class="flex min-h-11 items-center gap-3 rounded-md px-3 text-foreground no-underline hover:bg-muted aria-[current=page]:bg-primary aria-[current=page]:text-primary-foreground"
            aria-current={app.route === e.route ? 'page' : undefined}
          >
            <e.icon size={18} aria-hidden="true" />{e.title}
          </a>
        </li>
      {/each}
    </ul>
  </nav>
  <main class="min-w-0 flex-1 p-4 md:p-8">
    <div class="mx-auto max-w-3xl">{@render children()}</div>
  </main>
</div>
