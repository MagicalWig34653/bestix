<script lang="ts">
  import * as Alert from '$lib/components/ui/alert';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  let name = $state('');
  let message = $state('');
  let error = $state('');
  const load = async () => {
    const settings = await api<{ app_name: string }>('/settings');
    name = settings.app_name;
    return settings;
  };

  async function save(event: Event) {
    event.preventDefault();
    message = error = '';
    try {
      await api('/settings', 'PUT', { app_name: name });
      name = name.trim();
      app.rename(name);
      message = 'Gespeichert.';
    } catch (e) {
      error = (e as Error).message;
    }
  }
</script>

<Page title="Einstellungen">
  <Load {load} rows={1}>
    {#snippet children()}
      <Card.Root>
        <Card.Content>
          <form class="flex flex-col gap-4" onsubmit={save} novalidate>
            <Field id="app-name" label="Name des Systems" help="Steht oben im Menü, auf der Anmeldeseite und im Titel des Browsers." bind:value={name} />
            {#if error}<Alert.Root variant="destructive"><Alert.Description>{error}</Alert.Description></Alert.Root>{/if}
            <div class="flex items-center gap-3">
              <Button type="submit" class="min-h-11">Speichern</Button>
              <span role="status">{message}</span>
            </div>
          </form>
        </Card.Content>
      </Card.Root>
    {/snippet}
  </Load>
</Page>
