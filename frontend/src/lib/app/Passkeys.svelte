<script lang="ts">
  import { api, formatTime } from '$lib/api';
  import { addPasskey, passkeysSupported, type Passkey } from '$lib/passkeys';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import Field from './Field.svelte';
  import FormDialog from './FormDialog.svelte';
  import Load from './Load.svelte';
  import Notice from './Notice.svelte';

  let list = $state<ReturnType<typeof Load>>();
  let adding = $state(false);
  let removing = $state(false);
  let target = $state<Passkey>();
  let name = $state('');
  let password = $state('');
  let message = $state('');

  const load = () => api<Passkey[]>('/account/passkeys');

  async function add() {
    if (!name.trim()) throw new Error('Bitte geben Sie dem Passkey einen Namen, zum Beispiel „Mein Telefon“.');
    await addPasskey(name, password);
    message = 'Passkey gespeichert. Sie können sich jetzt damit anmelden.';
    await list?.reload();
  }

  async function remove() {
    await api(`/account/passkeys/${target?.id}`, 'DELETE');
    message = 'Passkey entfernt.';
    await list?.reload();
  }
</script>

<Card.Root class="mb-4">
  <Card.Content class="flex flex-col gap-3">
    <h2 class="m-0 text-lg font-semibold">Passkeys</h2>
    <p class="m-0 text-sm text-muted-foreground">
      Anmelden mit Fingerabdruck, Gesicht oder Geräte-Code statt Passwort. Nach einem neuen Passwort-Link müssen Sie
      Passkeys neu anlegen.
    </p>
    {#if message}<Notice kind="success" class="py-2">{message}</Notice>{/if}
    <Load {load} rows={1} bind:this={list}>
      {#snippet children(passkeys: Passkey[])}
        {#if passkeys.length === 0}
          <p class="m-0">Noch kein Passkey.</p>
        {:else}
          <ul class="m-0 flex list-none flex-col divide-y p-0">
            {#each passkeys as passkey (passkey.id)}
              <li class="flex flex-wrap items-center justify-between gap-2 py-2">
                <div>
                  <p class="m-0 font-medium">{passkey.name}</p>
                  <p class="m-0 text-sm text-muted-foreground">
                    Angelegt {formatTime(passkey.created_at)} · {passkey.last_used_at
                      ? `zuletzt benutzt ${formatTime(passkey.last_used_at)}`
                      : 'noch nie benutzt'}
                  </p>
                </div>
                <Button
                  variant="outline"
                  class="min-h-11 text-destructive"
                  aria-label="Passkey „{passkey.name}“ entfernen"
                  onclick={() => {
                    target = passkey;
                    message = '';
                    removing = true;
                  }}>Entfernen</Button
                >
              </li>
            {/each}
          </ul>
        {/if}
      {/snippet}
    </Load>
    {#if passkeysSupported()}
      <div>
        <Button
          class="min-h-11"
          onclick={() => {
            name = password = message = '';
            adding = true;
          }}>Passkey hinzufügen</Button
        >
      </div>
    {:else}
      <p class="m-0 text-sm text-muted-foreground">
        Dieser Browser kann hier keine Passkeys anlegen. Dafür muss die Seite mit https geöffnet sein.
      </p>
    {/if}
  </Card.Content>
</Card.Root>

<FormDialog
  bind:open={adding}
  title="Passkey hinzufügen"
  description="Danach fragt Ihr Gerät nach Fingerabdruck, Gesicht oder Code."
  action="Weiter"
  onsubmit={add}
>
  <Field id="passkey-name" label="Name, um ihn wiederzuerkennen" autocomplete="off" bind:value={name} />
  <Field id="passkey-password" label="Ihr Passwort" type="password" autocomplete="current-password" bind:value={password} />
</FormDialog>

<FormDialog
  bind:open={removing}
  title="Passkey „{target?.name}“ entfernen?"
  description="Mit ihm kann sich dann niemand mehr anmelden. Löschen Sie ihn auch in der Passwortverwaltung Ihres Geräts."
  action="Passkey entfernen"
  destructive
  onsubmit={remove}
/>
