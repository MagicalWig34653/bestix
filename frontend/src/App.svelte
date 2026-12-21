<script lang="ts">
  import * as Alert from '$lib/components/ui/alert';
  import { Button } from '$lib/components/ui/button';
  import Shell from '$lib/app/Shell.svelte';
  import { app } from '$lib/app/state.svelte';
  import Account from './pages/Account.svelte';
  import Assistant from './pages/Assistant.svelte';
  import Groups from './pages/Groups.svelte';
  import Login from './pages/Login.svelte';
  import Overview from './pages/Overview.svelte';
  import People from './pages/People.svelte';
  import SettingsPage from './pages/Settings.svelte';
  import SetPassword from './pages/SetPassword.svelte';

  const pages = {
    '/': Overview,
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

  const linkToken = $derived(app.route.startsWith('/set-password/') ? app.route.slice('/set-password/'.length) : '');
  const allowed = $derived(!needs[app.route] || app.can(needs[app.route]));
  const Current = $derived(pages[app.route as keyof typeof pages] ?? Overview);
</script>

{#if error}
  <main class="mx-auto max-w-sm p-4">
    <Alert.Root variant="destructive">
      <Alert.Title>Die Seite ließ sich nicht laden</Alert.Title>
      <Alert.Description>
        <p>{error}</p>
        <Button variant="outline" class="mt-2 min-h-11" onclick={start}>Erneut versuchen</Button>
      </Alert.Description>
    </Alert.Root>
  </main>
{:else if ready}
  {#if linkToken}
    {#key linkToken}<SetPassword token={linkToken} />{/key}
  {:else if !app.me}
    <Login />
  {:else}
    <Shell>
      {#if allowed}
        {#key app.route}<Current />{/key}
      {:else}
        <Alert.Root>
          <Alert.Title>Diese Seite ist für Sie nicht freigeschaltet</Alert.Title>
          <Alert.Description
            >Wer Personen verwaltet, kann Ihnen das Recht geben. <a href="#/">Zur Übersicht</a></Alert.Description
          >
        </Alert.Root>
      {/if}
    </Shell>
  {/if}
{/if}
