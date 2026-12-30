<script lang="ts">
  import { Copy, Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatTime, type Token } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import SecretDialog from '$lib/app/SecretDialog.svelte';
  import { app } from '$lib/app/state.svelte';

  const load = () => api<Token[]>('/tokens');

  let createOpen = $state(false);
  let revokeOpen = $state(false);
  let target = $state<Token | null>(null);
  let name = $state('');
  let password = $state('');
  let token = $state('');
  let loader = $state<{ reload: () => Promise<void> }>();
  const refresh = async () => loader?.reload();

  let address = $state<HTMLElement | null>(null);
  let copied = $state<boolean | null>(null);

  async function copyAddress() {
    try {
      await navigator.clipboard.writeText(app.me!.mcp_url);
      copied = true;
    } catch {
      // No clipboard (plain http): mark it, so that only "copy" is left to do.
      getSelection()?.selectAllChildren(address!);
      copied = false;
    }
  }

  async function create() {
    token = (await api<{ token: string }>('/tokens', 'POST', { name, password })).token;
    await refresh();
  }

  async function revoke() {
    await api(`/tokens/${target!.id}`, 'DELETE');
    await refresh();
  }
</script>

<Page title="Assistent" intro="Ein KI-Assistent kann für Sie arbeiten, mit genau Ihren Rechten.">
  <Card.Root class="mb-4">
    <Card.Content>
      <h2 class="m-0 mb-2 text-lg font-semibold">So verbinden Sie ihn</h2>
      <p class="m-0">Im Assistenten eine neue Verbindung mit dieser Adresse hinzufügen (dort oft „Konnektor“ oder „MCP-Server“ genannt):</p>
      <div class="my-3 flex flex-wrap items-center gap-3">
        <code bind:this={address} class="min-w-0 rounded-md border border-input px-3 py-2 break-all">{app.me?.mcp_url}</code>
        <Button class="min-h-11" onclick={copyAddress}>
          <Copy size={18} aria-hidden="true" />{copied ? 'Adresse kopiert' : 'Adresse kopieren'}
        </Button>
      </div>
      {#if copied === false}
        <p class="m-0 mb-2 text-sm" role="status">Die Adresse ist jetzt markiert. Bitte über das Menü kopieren.</p>
      {/if}
      <p class="m-0">Der Assistent öffnet dann im Browser eine Anmeldung bei Bestix. Dort wählen Sie „Erlauben“.</p>
      <div class="mt-4 border-t pt-4">
        <p class="m-0 text-sm text-muted-foreground">
          Kann Ihr Assistent keine Anmeldung öffnen, erstellen Sie einen Zugangsschlüssel und tragen ihn
          dort ein (das Feld heißt oft „Bearer-Token“).
        </p>
        <p class="m-0 mt-2 text-sm text-muted-foreground">Nach einem neuen Passwort-Link müssen Sie den Assistenten neu verbinden.</p>
        <Button
          variant="outline"
          class="mt-2 min-h-11"
          onclick={() => {
            name = password = '';
            createOpen = true;
          }}><Plus size={18} aria-hidden="true" />Schlüssel erstellen</Button
        >
      </div>
    </Card.Content>
  </Card.Root>
  <Load bind:this={loader} {load} rows={2}>
    {#snippet children(tokens)}
      {#if tokens.length === 0}
        <p class="text-muted-foreground">Noch ist kein Assistent verbunden.</p>
      {:else}
        <ul class="m-0 flex list-none flex-col gap-3 p-0">
          {#each tokens as entry (entry.id)}
            <li>
              <Card.Root>
                <Card.Content class="flex flex-wrap items-center gap-3">
                  <div class="min-w-0 flex-1 basis-56">
                    <h2 class="m-0 text-base font-semibold break-words">{entry.name}</h2>
                    <p class="m-0 text-sm text-muted-foreground">
                      {entry.connection ? 'Mit Anmeldung verbunden' : 'Schlüssel erstellt'} {formatTime(entry.created_at)}
                    </p>
                    <p class="m-0 text-sm text-muted-foreground">
                      {entry.last_used_at ? `Zuletzt benutzt ${formatTime(entry.last_used_at)}` : 'Noch nie benutzt'}
                    </p>
                  </div>
                  <Button
                    variant="outline"
                    class="min-h-11 text-destructive"
                    onclick={() => {
                      target = entry;
                      revokeOpen = true;
                    }}>Entziehen</Button
                  >
                </Card.Content>
              </Card.Root>
            </li>
          {/each}
        </ul>
      {/if}
    {/snippet}
  </Load>
</Page>

<FormDialog bind:open={createOpen} title="Schlüssel erstellen" action="Erstellen" onsubmit={create}>
  <Field id="token-name" label="Wofür?" placeholder="z. B. Assistent auf dem Laptop" autocomplete="off" bind:value={name} />
  <Field id="token-password" label="Ihr Passwort" type="password" autocomplete="current-password" bind:value={password} />
</FormDialog>
<FormDialog
  bind:open={revokeOpen}
  title="Zugang „{target?.name}“ entziehen?"
  description={target?.connection
    ? 'Der Assistent kann sofort nichts mehr tun. Für eine neue Verbindung fügen Sie ihn im Assistenten erneut hinzu.'
    : 'Der Assistent kann sofort nichts mehr tun. Für eine neue Verbindung erstellen Sie einen neuen Schlüssel.'}
  action="Zugang entziehen"
  destructive
  onsubmit={revoke}
/>
<SecretDialog
  bind:value={token}
  title="Ihr Schlüssel"
  description="Jetzt kopieren: Er wird nur dieses eine Mal angezeigt. Wer ihn hat, kann in Ihrem Namen arbeiten."
/>
