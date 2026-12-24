<script lang="ts">
  import { Monitor, Moon, Sun } from '@lucide/svelte';
  import { turnIn } from '$lib/motion';
  import Notice from '$lib/app/Notice.svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, type Me } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Page from '$lib/app/Page.svelte';
  import Passkeys from '$lib/app/Passkeys.svelte';
  import { app, type Theme } from '$lib/app/state.svelte';

  const themes: { id: Theme; title: string; icon: typeof Sun }[] = [
    { id: 'system', title: 'Wie das Gerät', icon: Monitor },
    { id: 'light', title: 'Hell', icon: Sun },
    { id: 'dark', title: 'Dunkel', icon: Moon },
  ];

  let name = $state(app.me?.name ?? '');
  let nameMessage = $state('');
  let nameError = $state('');
  let current = $state('');
  let password = $state('');
  let passwordMessage = $state('');
  let passwordError = $state('');
  let logoutError = $state('');

  let savingName = $state(false);
  let savingPassword = $state(false);

  async function saveName(event: Event) {
    event.preventDefault();
    if (savingName) return;
    nameMessage = nameError = '';
    savingName = true;
    try {
      await api('/account/name', 'PUT', { name });
      app.signedIn(await api<Me>('/me'));
      nameMessage = 'Gespeichert.';
    } catch (e) {
      nameError = (e as Error).message;
    } finally {
      savingName = false;
    }
  }

  async function savePassword(event: Event) {
    event.preventDefault();
    if (savingPassword) return;
    passwordMessage = passwordError = '';
    savingPassword = true;
    try {
      await api('/account/password', 'PUT', { current, password });
      current = password = '';
      passwordMessage = 'Passwort geändert. Andere Geräte wurden abgemeldet.';
    } catch (e) {
      passwordError = (e as Error).message;
    } finally {
      savingPassword = false;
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
  {#if logoutError}<Notice kind="error" class="mb-4">{logoutError}</Notice>{/if}
  <Card.Root class="mb-4">
    <Card.Content>
      <form class="flex flex-col gap-4" onsubmit={saveName} novalidate>
        <Field id="own-name" label="Ihr Name" autocomplete="name" bind:value={name} />
        {#if nameError}<Notice kind="error">{nameError}</Notice>{/if}
        <div class="flex items-center gap-3">
          <Button type="submit" class="min-h-11" disabled={savingName} busy={savingName} failed={!!nameError} done="Gespeichert">Namen speichern</Button>{#if nameMessage}<Notice kind="success" class="py-2">{nameMessage}</Notice>{/if}
        </div>
      </form>
    </Card.Content>
  </Card.Root>
  <Passkeys />
  <Card.Root class="mb-4">
    <Card.Content>
      <form class="flex flex-col gap-4" onsubmit={savePassword} novalidate>
        <h2 class="m-0 text-lg font-semibold">Passwort ändern</h2>
        <Field id="current-password" label="Bisheriges Passwort" type="password" autocomplete="current-password" bind:value={current} />
        <Field id="new-password" label="Neues Passwort" type="password" autocomplete="new-password" help="Mindestens 10 Zeichen." bind:value={password} />
        {#if passwordError}<Notice kind="error">{passwordError}</Notice>{/if}
        <div class="flex flex-wrap items-center gap-3">
          <Button type="submit" class="min-h-11" disabled={savingPassword} busy={savingPassword} failed={!!passwordError} done="Geändert">Passwort ändern</Button>{#if passwordMessage}<Notice kind="success" class="py-2">{passwordMessage}</Notice>{/if}
        </div>
      </form>
    </Card.Content>
  </Card.Root>
  <Card.Root>
    <Card.Content>
      <fieldset class="m-0 border-0 p-0">
        <legend class="mb-2 text-lg font-semibold">Darstellung</legend>
        <p class="mt-0 text-sm text-muted-foreground">Gilt nur in diesem Browser.</p>
        <div class="flex flex-wrap gap-1 md:gap-2">
          {#each themes as theme (theme.id)}
            <Button
              variant={app.theme === theme.id ? 'default' : 'outline'}
              class="min-h-11 max-md:px-2.5"
              aria-pressed={app.theme === theme.id}
              onclick={(e: MouseEvent) => {
                app.setTheme(theme.id);
                turnIn((e.currentTarget as HTMLElement).querySelector('svg')!);
              }}><theme.icon size={18} aria-hidden="true" />{theme.title}</Button
            >
          {/each}
        </div>
      </fieldset>
    </Card.Content>
  </Card.Root>
</Page>
