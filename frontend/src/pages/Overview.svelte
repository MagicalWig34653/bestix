<script lang="ts">
  import { CircleCheck, CircleAlert } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api } from '$lib/api';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  const load = () => api<{ database: boolean; version: string }>('/status');
</script>

<Page title="Übersicht" intro="So geht es dem System gerade.">
  <Load {load} rows={1} fresh>
    {#snippet children(status, reload)}
      <Card.Root class="mb-4">
        <Card.Content class="flex flex-wrap items-center gap-3">
          {#if status.database}
            <CircleCheck class="shrink-0 text-primary" size={32} aria-hidden="true" />
            <div class="min-w-0 flex-1">
              <h2 class="m-0 text-lg font-semibold">Alles in Ordnung</h2>
              <p class="m-0 text-sm text-muted-foreground">Der Dienst läuft und die Datenbank antwortet.</p>
            </div>
          {:else}
            <CircleAlert class="shrink-0 text-destructive" size={32} aria-hidden="true" />
            <div class="min-w-0 flex-1">
              <h2 class="m-0 text-lg font-semibold">Die Datenbank antwortet nicht</h2>
              <p class="m-0 text-sm text-muted-foreground">Bitte geben Sie der Person Bescheid, die den Server betreut.</p>
            </div>
          {/if}
          <Button variant="outline" class="min-h-11" onclick={reload}>Neu prüfen</Button>
        </Card.Content>
      </Card.Root>
      <p class="mt-0 mb-4 text-sm text-muted-foreground">Version {status.version}</p>
    {/snippet}
  </Load>
  <Card.Root>
    <Card.Content>
      <h2 class="m-0 mb-1 text-lg font-semibold">Noch gibt es hier nichts zu verwalten</h2>
      <p class="m-0 text-muted-foreground">
        Veranstaltungen und Tickets kommen später dazu. Bis dahin können Sie Ihr Team einrichten.
      </p>
      {#if app.can('users.manage')}
        <Button href="#/people" class="mt-4 min-h-11">Personen einladen</Button>
      {/if}
    </Card.Content>
  </Card.Root>
</Page>
