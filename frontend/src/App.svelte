<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import Notice from '$lib/app/Notice.svelte';
  import Shell from '$lib/app/Shell.svelte';
  import { overview, pages } from '$lib/app/pages';
  import { app } from '$lib/app/state.svelte';
  import Authorize from './pages/Authorize.svelte';
  import EventForm from './pages/EventForm.svelte';
  import Login from './pages/Login.svelte';
  import SetPassword from './pages/SetPassword.svelte';
  import Shop from './shop/Shop.svelte';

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
  // What an assistant asks for, see Authorize.svelte.
  const authorize = $derived(app.route.startsWith('/authorize?') ? app.route.slice('/authorize?'.length) : '');
  // "new" or the number of an event.
  const eventId = $derived(app.route.match(/^\/events\/(new|\d+)$/)?.[1] ?? '');
  // Any other address shows the overview.
  const page = $derived(pages.find((p) => p.route === app.route) ?? overview);
  // One event lives under the list of events.
  const allowed = $derived(eventId === 'new' ? app.may('events.manage') : eventId ? app.organizer !== null : page.open());
  const Current = $derived(page.component);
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
  {:else if authorize}
    {#key authorize}<Authorize query={authorize} />{/key}
  {:else}
    <Shell>
      {#if allowed}
        {#key `${app.route} ${app.organizer?.id ?? 0}`}
          {#if eventId}<EventForm id={eventId === 'new' ? null : Number(eventId)} />{:else}<Current />{/if}
        {/key}
      {:else}
        <Notice kind="warning" title="Diese Seite ist für Sie nicht freigeschaltet">
          Wer Personen verwaltet, kann Ihnen das Recht geben. <a class="block min-h-11 py-2 font-medium" href="#/">Zur Übersicht</a>
        </Notice>
      {/if}
    </Shell>
  {/if}
{/if}
