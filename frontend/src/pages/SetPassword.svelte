<script lang="ts">
  import Notice from '$lib/app/Notice.svelte';
  import { Button } from '$lib/components/ui/button';
  import { api } from '$lib/api';
  import AuthFrame from '$lib/app/AuthFrame.svelte';
  import Field from '$lib/app/Field.svelte';
  import Loading from '$lib/app/Loading.svelte';
  import { app } from '$lib/app/state.svelte';
  import { untrack } from 'svelte';

  let { token }: { token: string } = $props();
  let email = $state('');
  let invalid = $state('');
  let password = $state('');
  let repeat = $state('');
  let error = $state('');
  let done = $state(false);
  let busy = $state(false);

  untrack(async () => {
    try {
      email = (await api<{ email: string }>('/password-link/check', 'POST', { token })).email;
    } catch (e) {
      invalid = (e as Error).message;
    }
  });

  async function submit(event: Event) {
    event.preventDefault();
    error = '';
    if (password !== repeat) {
      error = 'Die beiden Passwörter sind verschieden. Bitte geben Sie zweimal dasselbe ein.';
      return;
    }
    busy = true;
    try {
      await api('/password-link/use', 'POST', { token, password });
      // The service ended this person's sessions; someone else signed in here stays.
      if (app.me?.email === email) app.signedIn(null);
      done = true;
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<AuthFrame title="Passwort festlegen">
  {#if done}
    <p class="mt-0">Das Passwort ist gespeichert.{app.me ? '' : ' Sie können sich jetzt anmelden.'}</p>
    <Button class="min-h-11 w-full" onclick={() => (location.hash = '/')}>{app.me ? 'Zur Übersicht' : 'Zur Anmeldung'}</Button>
  {:else if invalid}
    <Notice kind="error">{invalid}</Notice>
    <Button variant="outline" class="mt-4 min-h-11 w-full" onclick={() => (location.hash = '/')}>Zur Anmeldung</Button>
  {:else if email}
    <form class="flex flex-col gap-4" onsubmit={submit} novalidate>
      <p class="m-0 break-words">Für <strong>{email}</strong></p>
      <p class="m-0 text-sm text-muted-foreground">
        Falls Sie schon Passkeys oder verbundene Assistenten haben: Sie gelten danach nicht mehr.
      </p>
      <input type="email" autocomplete="username" value={email} class="hidden" readonly />
      <Field id="new-password" label="Neues Passwort" type="password" autocomplete="new-password" help="Mindestens 10 Zeichen." bind:value={password} />
      <Field id="repeat-password" label="Noch einmal" type="password" autocomplete="new-password" bind:value={repeat} />
      {#if error}<Notice kind="error">{error}</Notice>{/if}
      <Button type="submit" class="min-h-11" disabled={busy} {busy} failed={!!error}>Passwort speichern</Button>
    </form>
  {:else}
    <Loading rows={2} />
  {/if}
</AuthFrame>
