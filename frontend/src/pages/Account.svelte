<script lang="ts">
  import * as Alert from '$lib/components/ui/alert';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, type Me } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app, type Theme } from '$lib/app/state.svelte';

  const themes: { id: Theme; title: string }[] = [
    { id: 'system', title: 'Wie das Gerät' },
    { id: 'light', title: 'Hell' },
    { id: 'dark', title: 'Dunkel' },
  ];

  let name = $state(app.me?.name ?? '');
  let nameMessage = $state('');
  let nameError = $state('');
  let current = $state('');
  let password = $state('');
  let passwordMessage = $state('');
  let passwordError = $state('');
  let logoutError = $state('');

  async function saveName(event: Event) {
    event.preventDefault();
    nameMessage = nameError = '';
    try {
      await api('/account/name', 'PUT', { name });
      app.signedIn(await api<Me>('/me'));
      nameMessage = 'Gespeichert.';
    } catch (e) {
      nameError = (e as Error).message;
    }
  }

  async function savePassword(event: Event) {
    event.preventDefault();
    passwordMessage = passwordError = '';
    try {
      await api('/account/password', 'PUT', { current, password });
      current = password = '';
      passwordMessage = 'Passwort geändert. Andere Geräte wurden abgemeldet.';
    } catch (e) {
      passwordError = (e as Error).message;
    }
  }

  async function logout() {
    logoutError = '';
    try {
      await api('/logout', 'POST');
      app.signedIn(null);
      location.hash = '/';
    } catch (e) {
      logoutError = (e as Error).message;
    }
  }
</script>

<Page title="Mein Konto" intro={app.me?.email ?? ''}>
  {#snippet actions()}
    <Button variant="outline" class="min-h-11" onclick={logout}>Abmelden</Button>
  {/snippet}
  {#if logoutError}<Alert.Root variant="destructive" class="mb-4"><Alert.Description>{logoutError}</Alert.Description></Alert.Root>{/if}
  <Card.Root class="mb-4">
    <Card.Content>
      <form class="flex flex-col gap-4" onsubmit={saveName} novalidate>
        <Field id="own-name" label="Ihr Name" autocomplete="name" bind:value={name} />
        {#if nameError}<Alert.Root variant="destructive"><Alert.Description>{nameError}</Alert.Description></Alert.Root>{/if}
        <div class="flex items-center gap-3">
          <Button type="submit" class="min-h-11">Namen speichern</Button><span role="status">{nameMessage}</span>
        </div>
      </form>
    </Card.Content>
  </Card.Root>
  <Card.Root class="mb-4">
    <Card.Content>
      <form class="flex flex-col gap-4" onsubmit={savePassword} novalidate>
        <h2 class="m-0 text-lg font-semibold">Passwort ändern</h2>
        <Field id="current-password" label="Bisheriges Passwort" type="password" autocomplete="current-password" bind:value={current} />
        <Field id="new-password" label="Neues Passwort" type="password" autocomplete="new-password" help="Mindestens 10 Zeichen." bind:value={password} />
        {#if passwordError}<Alert.Root variant="destructive"><Alert.Description>{passwordError}</Alert.Description></Alert.Root>{/if}
        <div class="flex flex-wrap items-center gap-3">
          <Button type="submit" class="min-h-11">Passwort ändern</Button><span role="status">{passwordMessage}</span>
        </div>
      </form>
    </Card.Content>
  </Card.Root>
  <Card.Root>
    <Card.Content>
      <fieldset class="m-0 border-0 p-0">
        <legend class="mb-2 text-lg font-semibold">Darstellung</legend>
        <p class="mt-0 text-sm text-muted-foreground">Gilt nur in diesem Browser.</p>
        <div class="flex flex-wrap gap-2">
          {#each themes as theme (theme.id)}
            <Button
              variant={app.theme === theme.id ? 'default' : 'outline'}
              class="min-h-11"
              aria-pressed={app.theme === theme.id}
              onclick={() => app.setTheme(theme.id)}>{theme.title}</Button
            >
          {/each}
        </div>
      </fieldset>
    </Card.Content>
  </Card.Root>
</Page>
