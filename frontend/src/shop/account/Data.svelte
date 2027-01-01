<script lang="ts">
  import { KeyRound } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { passkeysSupported } from '$lib/passkeys';
  import { buyer, type Account } from '$lib/shop/account.svelte';
  import Input from '../Input.svelte';

  let { account, organizer, base }: { account: Account; organizer: string; base: string } = $props();

  // The form starts from what is saved and keeps what is typed.
  // svelte-ignore state_referenced_locally
  let form = $state({
    name: account.name,
    street: account.street,
    postal_code: account.postal_code,
    city: account.city,
    newsletter: account.newsletter,
  });
  let saved = $state(false);
  let error = $state('');
  let busy = $state(false);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    busy = true;
    saved = false;
    error = '';
    try {
      await buyer.call('', 'PUT', form);
      await buyer.refresh();
      saved = true;
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }

  let passkeyName = $state('');
  let passkeyError = $state('');
  let adding = $state(false);
  async function addPasskey(e: SubmitEvent) {
    e.preventDefault();
    passkeyError = '';
    adding = true;
    try {
      await buyer.addPasskey(passkeyName.trim() || 'Mein Gerät');
      passkeyName = '';
    } catch (e) {
      passkeyError = (e as Error).message;
    } finally {
      adding = false;
    }
  }
  async function removePasskey(id: number) {
    passkeyError = '';
    try {
      await buyer.call(`/passkeys/${id}`, 'DELETE');
      await buyer.refresh();
    } catch (e) {
      passkeyError = (e as Error).message;
    }
  }

  let deleteOpen = $state(false);
  async function remove() {
    await buyer.remove();
    location.hash = base || '/';
  }
</script>

<Card.Root class="mb-4">
  <Card.Content>
    <form class="flex flex-col gap-4" onsubmit={save} oninput={() => (saved = false)} novalidate>
      <h2 class="m-0 text-lg font-semibold">Meine Daten</h2>
      <p class="m-0 text-sm text-muted-foreground break-words">E-Mail: {account.email}</p>
      <Input id="own-name" label="Name" autocomplete="name" bind:value={form.name} />
      <Input id="own-street" label="Straße und Hausnummer" autocomplete="street-address" bind:value={form.street} />
      <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)] gap-3">
        <Input id="own-postal" label="Postleitzahl" autocomplete="postal-code" bind:value={form.postal_code} />
        <Input id="own-city" label="Ort" autocomplete="address-level2" bind:value={form.city} />
      </div>
      <label class="flex min-h-11 items-center gap-3">
        <Checkbox bind:checked={form.newsletter} />
        <span>Ich möchte Neuigkeiten von {organizer} per E-Mail erhalten.</span>
      </label>
      {#if error}<Notice kind="error">{error}</Notice>{/if}
      <div class="flex flex-wrap items-center gap-3">
        <Button type="submit" class="min-h-11" disabled={busy} {busy}>Speichern</Button>
        {#if saved}<Notice kind="success" class="py-2">Gespeichert.</Notice>{/if}
      </div>
    </form>
  </Card.Content>
</Card.Root>

{#if passkeysSupported()}
  <Card.Root class="mb-4">
    <Card.Content class="flex flex-col gap-3">
      <h2 class="m-0 text-lg font-semibold">Passkeys</h2>
      <p class="m-0 text-sm text-muted-foreground">Damit melden Sie sich ohne E-Mail an, mit Fingerabdruck, Gesicht oder Gerätecode.</p>
      {#if account.passkeys.length}
        <ul class="m-0 list-none p-0">
          {#each account.passkeys as key (key.id)}
            <li class="flex flex-wrap items-center justify-between gap-3 border-t py-2 first:border-t-0">
              <span class="min-w-0 break-words">{key.name}</span>
              <Button variant="outline" class="min-h-11 text-destructive" onclick={() => removePasskey(key.id)} aria-label="Passkey {key.name} entfernen">Entfernen</Button>
            </li>
          {/each}
        </ul>
      {/if}
      {#if account.fresh}
        <form class="flex flex-col gap-3" onsubmit={addPasskey}>
          <Input id="passkey-name" label="Name für den Passkey (zum Beispiel Handy)" bind:value={passkeyName} />
          <Button type="submit" variant="outline" class="min-h-11 self-start" disabled={adding} busy={adding}>
            <KeyRound size={18} aria-hidden="true" />Passkey hinzufügen
          </Button>
        </form>
      {:else}
        <p class="m-0 text-sm">Zum Hinzufügen melden Sie sich bitte ab und neu an.</p>
      {/if}
      {#if passkeyError}<Notice kind="error">{passkeyError}</Notice>{/if}
    </Card.Content>
  </Card.Root>
{/if}

<Card.Root>
  <Card.Content class="flex flex-col gap-3">
    <h2 class="m-0 text-lg font-semibold">Konto löschen</h2>
    <p class="m-0 text-sm text-muted-foreground">Bestellungen und Rechnungen bleiben so lange gespeichert, wie das Gesetz es verlangt.</p>
    <Button variant="outline" class="min-h-11 self-start text-destructive" onclick={() => (deleteOpen = true)}>Konto löschen</Button>
  </Card.Content>
</Card.Root>

<FormDialog
  bind:open={deleteOpen}
  title="Konto löschen?"
  description="Ihr Konto, Ihre Passkeys und Ihre Neuigkeiten-Einstellung werden entfernt. Ihre Karten bleiben gültig. Bestellungen und Rechnungen bleiben für die gesetzliche Frist gespeichert."
  action="Konto löschen"
  destructive
  answer={false}
  onsubmit={remove}
/>
