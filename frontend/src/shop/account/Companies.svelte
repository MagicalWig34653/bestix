<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { tick } from 'svelte';
  import { ApiError } from '$lib/api';
  import { buyer, type Account, type Address, type Company, type Member } from '$lib/shop/account.svelte';
  import Input from '../Input.svelte';

  let { account }: { account: Account } = $props();

  const blank = (): Address => ({ name: '', street: '', postal_code: '', city: '' });
  const ROLE = { admin: 'verwaltet die Firma', member: 'Mitglied', invited: 'eingeladen' };

  let error = $state('');
  let message = $state('');
  async function act(action: () => Promise<unknown>, done = '') {
    error = message = '';
    try {
      await action();
      await buyer.refresh();
      message = done;
    } catch (e) {
      error = (e as Error).message;
    }
  }

  // One window for a new company and for changing the billing address.
  let formOpen = $state(false);
  let editing = $state(0);
  let form = $state(blank());
  function edit(company: Company | null) {
    editing = company?.id ?? 0;
    form = company
      ? { name: company.name, street: company.street, postal_code: company.postal_code, city: company.city }
      : blank();
    missing = {};
    formOpen = true;
  }

  const FIELDS = [
    { field: 'name', id: 'company-name', ask: 'Bitte geben Sie den Namen der Firma an.' },
    { field: 'street', id: 'company-street', ask: 'Bitte geben Sie Straße und Hausnummer an.' },
    { field: 'postal_code', id: 'company-postal', ask: 'Bitte geben Sie die Postleitzahl an.' },
    { field: 'city', id: 'company-city', ask: 'Bitte geben Sie den Ort an.' },
  ] as const;
  let missing = $state<Partial<Record<keyof Address, string>>>({});
  /** Marks the fields and moves to the first of them. */
  async function point(found: typeof missing) {
    missing = found;
    await tick();
    const first = FIELDS.find((f) => found[f.field]);
    if (first) document.getElementById(first.id)?.focus();
  }
  async function save() {
    const found = Object.fromEntries(FIELDS.filter((f) => !form[f.field].trim()).map((f) => [f.field, f.ask]));
    if (Object.keys(found).length) {
      await point(found);
      throw new Error('Bitte ergänzen Sie die markierten Angaben.');
    }
    missing = {};
    try {
      await buyer.call(editing ? `/companies/${editing}` : '/companies', editing ? 'PUT' : 'POST', form);
    } catch (e) {
      if (e instanceof ApiError && e.field) await point({ [e.field]: e.message });
      throw e;
    }
    await buyer.refresh();
  }

  let inviteOpen = $state(false);
  let inviteTo = $state(0);
  let inviteEmail = $state('');
  function invite(company: Company) {
    inviteTo = company.id;
    inviteEmail = '';
    error = message = '';
    inviteOpen = true;
  }
  async function send() {
    await buyer.call(`/companies/${inviteTo}/members`, 'POST', { email: inviteEmail });
    await buyer.refresh();
    message = `Die Einladung an ${inviteEmail} ist unterwegs.`;
  }

  let removeOpen = $state(false);
  let removing = $state<{ company: Company; member: Member } | null>(null);
  // What leaving or removing means. The last person who accepted takes the company with them.
  const consequence = $derived.by(() => {
    if (!removing) return '';
    const { company, member } = removing;
    if (!member.me)
      return member.role === 'invited'
        ? 'Die Einladung gilt dann nicht mehr.'
        : `${member.email} sieht die Bestellungen der Firma dann nicht mehr.`;
    if (company.role !== 'invited' && !company.members.some((m) => !m.me && m.role !== 'invited'))
      return 'Sie sind die letzte Person. Das Firmenkonto wird gelöscht, offene Einladungen verfallen. Was Sie selbst für die Firma bestellt haben, bleibt in Ihrem Konto sichtbar.';
    return 'Die Bestellungen der Firma sind dann für Sie nicht mehr sichtbar.';
  });
  async function remove() {
    await buyer.call(`/companies/${removing!.company.id}/members/${removing!.member.id}`, 'DELETE');
    await buyer.refresh();
  }
</script>

{#if error}<Notice kind="error" class="mb-4">{error}</Notice>{/if}
{#if message}<Notice kind="success" class="mb-4">{message}</Notice>{/if}

{#each account.companies as company (company.id)}
  <Card.Root class="mb-4">
    <Card.Content class="flex flex-col gap-3">
      {#if company.role === 'invited'}
        <h2 class="m-0 text-lg font-semibold break-words">Einladung: {company.name}</h2>
        <p class="m-0">Als Mitglied sehen Sie die Bestellungen dieser Firma und können für sie bestellen.</p>
        <div class="flex flex-wrap gap-2">
          <Button class="min-h-11" onclick={() => act(() => buyer.call(`/companies/${company.id}/accept`, 'POST'), `Sie gehören jetzt zu ${company.name}.`)}>Annehmen</Button>
          <Button variant="outline" class="min-h-11" onclick={() => act(() => buyer.call(`/companies/${company.id}/members/${company.me}`, 'DELETE'))}>Ablehnen</Button>
        </div>
      {:else}
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="min-w-0 flex-1 basis-48">
            <h2 class="m-0 text-lg font-semibold break-words">{company.name}</h2>
            <p class="m-0 text-sm text-muted-foreground">Rechnungsadresse</p>
            <p class="m-0 break-words">{company.street}<br />{company.postal_code} {company.city}</p>
          </div>
          {#if company.role === 'admin'}
            <Button variant="outline" class="min-h-11" onclick={() => edit(company)} aria-label="Adresse von {company.name} ändern">Ändern</Button>
          {/if}
        </div>
        <div>
          <h3 class="m-0 text-base font-semibold">Personen</h3>
          <ul class="m-0 list-none p-0">
            {#each company.members as member (member.id)}
              <li class="flex flex-wrap items-center justify-between gap-2 border-t py-2 first:border-t-0">
                <div class="min-w-0 flex-1 basis-48">
                  <p class="m-0 break-words">{member.name || member.email}{member.me ? ' (Sie)' : ''}</p>
                  <p class="m-0 text-sm text-muted-foreground break-words">{member.name ? `${member.email} · ` : ''}{ROLE[member.role]}</p>
                </div>
                <div class="flex flex-wrap gap-2">
                  {#if company.role === 'admin' && !member.me && member.role !== 'invited'}
                    <Button variant="outline" class="min-h-11" onclick={() => act(() => buyer.call(`/companies/${company.id}/members/${member.id}`, 'PUT', { role: member.role === 'admin' ? 'member' : 'admin' }))}>
                      {member.role === 'admin' ? 'Nur noch Mitglied' : 'Verwalten lassen'}
                    </Button>
                  {/if}
                  {#if company.role === 'admin' || member.me}
                    <Button variant="outline" class="min-h-11 text-destructive" onclick={() => { removing = { company, member }; removeOpen = true; }}>
                      {member.me ? 'Firma verlassen' : 'Entfernen'}
                    </Button>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
        </div>
        {#if company.role === 'admin'}
          <Button variant="outline" class="min-h-11 self-start" onclick={() => invite(company)}>Person einladen</Button>
        {/if}
      {/if}
    </Card.Content>
  </Card.Root>
{/each}

<Card.Root>
  <Card.Content class="flex flex-col gap-3">
    {#if account.companies.length === 0}
      <h2 class="m-0 text-lg font-semibold">Gemeinsam als Firma bestellen</h2>
      <p class="m-0">Mehrere Personen teilen sich die Bestellungen und eine Rechnungsadresse.</p>
    {/if}
    <Button variant="outline" class="min-h-11 self-start" onclick={() => edit(null)}>Firmenkonto anlegen</Button>
  </Card.Content>
</Card.Root>

<FormDialog bind:open={formOpen} title={editing ? 'Rechnungsadresse ändern' : 'Firmenkonto anlegen'} action="Speichern" answer={false} onsubmit={save}>
  <Input id="company-name" label="Name der Firma" autocomplete="organization" error={missing.name} bind:value={form.name} />
  <Input id="company-street" label="Straße und Hausnummer" autocomplete="street-address" error={missing.street} bind:value={form.street} />
  <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)] gap-3">
    <Input id="company-postal" label="Postleitzahl" autocomplete="postal-code" error={missing.postal_code} bind:value={form.postal_code} />
    <Input id="company-city" label="Ort" autocomplete="address-level2" error={missing.city} bind:value={form.city} />
  </div>
</FormDialog>

<FormDialog bind:open={inviteOpen} title="Person einladen" description="Die Person bekommt eine E-Mail und muss die Einladung annehmen." action="Einladung senden" answer={false} onsubmit={send}>
  <Input id="invite-email" label="E-Mail" type="email" bind:value={inviteEmail} />
</FormDialog>

<FormDialog
  bind:open={removeOpen}
  title={removing?.member.me ? `„${removing.company.name}“ verlassen?` : `${removing?.member.email} entfernen?`}
  description={consequence}
  answer={false}
  action={removing?.member.me ? 'Verlassen' : 'Entfernen'}
  destructive
  onsubmit={remove}
/>
