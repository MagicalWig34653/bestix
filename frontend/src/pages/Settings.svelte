<script lang="ts">
  import Notice from '$lib/app/Notice.svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import ShopSettings from './ShopSettings.svelte';

  let name = $state('');
  let organizers = $state<{ id: number; name: string }[]>([]);
  let message = $state('');
  let error = $state('');
  let shops = $state<Record<number, ReturnType<typeof ShopSettings>>>({});
  const load = async () => {
    const settings = await api<{ app_name: string }>('/settings');
    name = settings.app_name;
    organizers = await api<{ id: number; name: string }[]>('/organizers/all').catch(() => app.me?.organizers ?? []);
    organizers = organizers.map((o) => ({ id: o.id, name: o.name }));
    return settings;
  };

  let busy = $state(false);
  async function save(event: Event) {
    event.preventDefault();
    if (busy) return;
    message = error = '';
    busy = true;
    try {
      await api('/settings', 'PUT', { app_name: name });
      for (const o of organizers) await api(`/organizers/${o.id}`, 'PUT', { name: o.name });
      for (const o of organizers) await shops[o.id]?.save();
      await app.refresh();
      name = name.trim();
      app.rename(name);
      message = 'Gespeichert.';
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<Page title="Einstellungen">
  <Load {load} rows={1}>
    {#snippet children()}
      <form onsubmit={save} novalidate>
        <Card.Root>
          <Card.Content class="flex flex-col gap-4">
            <Field id="app-name" label="Name des Systems" help="Steht oben im Menü, auf der Anmeldeseite und im Titel des Browsers." bind:value={name} />
            {#each organizers as organizer (organizer.id)}
              <Field
                id="organizer-{organizer.id}"
                label={organizers.length === 1 ? 'Veranstalter' : `Veranstalter ${organizer.id}`}
                help="So heißt Ihre Organisation in der Verwaltung und später auf Rechnungen."
                bind:value={organizer.name}
              />
            {/each}
          </Card.Content>
        </Card.Root>
        {#each organizers as organizer (organizer.id)}
          <ShopSettings bind:this={shops[organizer.id]} id={organizer.id} title={organizers.length === 1 ? 'Shop' : `Shop von ${organizer.name}`} />
        {/each}
        {#if error}<Notice kind="error" class="mt-4">{error}</Notice>{/if}
        <div class="mt-4 flex flex-wrap items-center gap-3">
          <Button type="submit" class="min-h-11" disabled={busy} {busy} failed={!!error} done="Gespeichert">Speichern</Button>
          {#if message}<Notice kind="success" class="py-2">{message}</Notice>{/if}
        </div>
      </form>
    {/snippet}
  </Load>
</Page>
