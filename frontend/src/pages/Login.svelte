<script lang="ts">
  import Notice from '$lib/app/Notice.svelte';
  import { Button } from '$lib/components/ui/button';
  import { api, type Me } from '$lib/api';
  import AuthFrame from '$lib/app/AuthFrame.svelte';
  import Field from '$lib/app/Field.svelte';
  import { app } from '$lib/app/state.svelte';
  import { passkeysSupported, signInWithPasskey } from '$lib/passkeys';

  let email = $state('');
  let password = $state('');
  let error = $state('');
  let busy = $state(false);
  // Each way to sign in shows its own work and failure.
  let passkeyBusy = $state(false);
  let passwordFailed = $state(false);

  async function passkey() {
    passkeyBusy = true;
    passwordFailed = false;
    error = '';
    try {
      app.signedIn(await signInWithPasskey());
    } catch (e) {
      error = (e as Error).message;
    } finally {
      passkeyBusy = false;
    }
  }

  async function submit(event: Event) {
    event.preventDefault();
    busy = true;
    passwordFailed = false;
    error = '';
    try {
      app.signedIn(await api<Me>('/login', 'POST', { email, password }));
    } catch (e) {
      error = (e as Error).message;
      passwordFailed = true;
    } finally {
      busy = false;
    }
  }
</script>

<AuthFrame title="Anmelden">
  {#if app.route.startsWith('/authorize?')}
    <p class="m-0 mb-4">Melden Sie sich an, um den Assistenten zu verbinden.</p>
  {/if}
  <form class="flex flex-col gap-4" onsubmit={submit} novalidate>
    <Field id="email" label="E-Mail-Adresse" type="email" autocomplete="username" bind:value={email} />
    <Field id="password" label="Passwort" type="password" autocomplete="current-password" bind:value={password} />
    {#if error}<Notice kind="error">{error}</Notice>{/if}
    <Button type="submit" class="min-h-11" disabled={busy || passkeyBusy} {busy} failed={passwordFailed}>Anmelden</Button>
    {#if passkeysSupported()}
      <Button type="button" variant="outline" class="min-h-11" disabled={busy || passkeyBusy} busy={passkeyBusy} failed={!!error} onclick={passkey}>Mit Passkey anmelden</Button>
    {/if}
    <p class="m-0 text-sm text-muted-foreground">
      Passwort vergessen? Wer Personen verwaltet, kann Ihnen einen neuen Link geben.
    </p>
  </form>
</AuthFrame>
