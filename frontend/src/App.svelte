<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import Notice from '$lib/app/Notice.svelte';
  import Shell from '$lib/app/Shell.svelte';
  import { app } from '$lib/app/state.svelte';
  import Account from './pages/Account.svelte';
  import Assistant from './pages/Assistant.svelte';
  import EventForm from './pages/EventForm.svelte';
  import Events from './pages/Events.svelte';
  import Groups from './pages/Groups.svelte';
  import Login from './pages/Login.svelte';
  import Overview from './pages/Overview.svelte';
  import People from './pages/People.svelte';
  import SettingsPage from './pages/Settings.svelte';
  import SetPassword from './pages/SetPassword.svelte';
  import Shop from './shop/Shop.svelte';

  const pages = {
    '/': Overview,
    '/events': Events,
    '/people': People,
    '/groups': Groups,
    '/assistant': Assistant,
    '/settings': SettingsPage,
    '/account': Account,
  } as const;
  const needs: Record<string, string> = { '/people': 'users.manage', '/groups': 'users.manage', '/settings': 'settings.manage' };

  let ready = $state(false);
  let error = $state('');
  async function start() {
    error = '';
    try {
      await app.start();
      ready = true;
    } catch (e) {
      error = (e as Error).message;
    }
  }
  start();
  // From the shop to the administration on the same address: its start-up has not run yet.
  let inShop = app.route.startsWith('/shop/');
  $effect(() => {
    const now = app.route.startsWith('/shop/');
    if (inShop && !now && app.shop === null) {
      ready = false;
      start();
    }
    inShop = now;
  });

  const linkToken = $derived(app.route.startsWith('/set-password/') ? app.route.slice('/set-password/'.length) : '');
  // "new" or the number of an event.
  const eventId = $derived(app.route.match(/^\/events\/(new|\d+)$/)?.[1] ?? '');
  const allowed = $derived(
    eventId === 'new' ? app.may('events.manage') : eventId || app.route === '/events' ? app.organizer !== null : !needs[app.route] || app.can(needs[app.route]),
  );
  const Current = $derived(pages[app.route as keyof typeof pages] ?? Overview);
</script>

{#if error}
  <main class="mx-auto max-w-sm p-4">
    <Notice kind="error" title="Die Seite ließ sich nicht laden">
      <p class="m-0">{error}</p>
      <Button variant="outline" class="mt-2 min-h-11" onclick={start}>Erneut versuchen</Button>
    </Notice>
  </main>
{:else if ready}
  {#if app.shop !== null || app.route.startsWith('/shop/')}
    <Shop />
  {:else if linkToken}
    {#key linkToken}<SetPassword token={linkToken} />{/key}
  {:else if !app.me}
    <Login />
  {:else}
    <Shell>
      {#if allowed}
        {#key `${app.route} ${app.organizer?.id ?? 0}`}
          {#if eventId}<EventForm id={eventId === 'new' ? null : Number(eventId)} />{:else}<Current />{/if}
        {/key}
      {:else}
        <Notice kind="warning" title="Diese Seite ist für Sie nicht freigeschaltet">
          Wer Personen verwaltet, kann Ihnen das Recht geben. <a href="#/">Zur Übersicht</a>
        </Notice>
      {/if}
    </Shell>
  {/if}
{/if}
