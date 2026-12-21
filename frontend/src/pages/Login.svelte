<script lang="ts">
  import * as Alert from '$lib/components/ui/alert';
  import { Button } from '$lib/components/ui/button';
  import { api, type Me } from '$lib/api';
  import AuthFrame from '$lib/app/AuthFrame.svelte';
  import Field from '$lib/app/Field.svelte';
  import { app } from '$lib/app/state.svelte';

  let email = $state('');
  let password = $state('');
  let error = $state('');
  let busy = $state(false);

  async function submit(event: Event) {
    event.preventDefault();
    busy = true;
    error = '';
    try {
      app.signedIn(await api<Me>('/login', 'POST', { email, password }));
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<AuthFrame title="Anmelden">
  <form class="flex flex-col gap-4" onsubmit={submit} novalidate>
    <Field id="email" label="E-Mail-Adresse" type="email" autocomplete="username" bind:value={email} />
    <Field id="password" label="Passwort" type="password" autocomplete="current-password" bind:value={password} />
    {#if error}<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>{/if}
    <Button type="submit" class="min-h-11" disabled={busy}>Anmelden</Button>
    <p class="m-0 text-sm text-muted-foreground">
      Passwort vergessen? Wer Personen verwaltet, kann Ihnen einen neuen Link geben.
    </p>
  </form>
</AuthFrame>
