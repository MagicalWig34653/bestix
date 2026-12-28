<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api, formatPrice, formatStart, parsePrice } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Page from '$lib/app/Page.svelte';
  import Unsaved from '$lib/app/Unsaved.svelte';
  import { app } from '$lib/app/state.svelte';

  interface Group {
    id: number;
    name: string;
    members: { email: string; registered: boolean }[];
    prices: { ticket_type_id: number; price_cents: number }[];
  }
  interface Data {
    groups: Group[];
    events: { id: number; name: string; starts_at: string; ticket_types: { id: number; name: string; price_cents: number }[] }[];
  }

  // What is typed into the price fields, by "group:ticket type", and what the service has saved.
  let prices = $state<Record<string, string>>({});
  let saved: Record<string, string> = {};
  const typed = (key: string) => (prices[key] ?? '').trim();
  const dirty = () => Object.keys(prices).some((key) => typed(key) !== (saved[key] ?? ''));
  let emails = $state<Record<number, string>>({});
  let failed = $state<Record<number, string>>({});
  let done = $state<Record<number, string>>({});

  const asText = (cents: number) => (cents / 100).toFixed(2).replace('.', ',');
  const load = async () => {
    const data = await api<Data>(`/organizers/${app.organizer!.id}/customer-groups`);
    const fresh: Record<string, string> = {};
    for (const group of data.groups)
      for (const price of group.prices) fresh[`${group.id}:${price.ticket_type_id}`] = asText(price.price_cents);
    // What is typed and not saved stays, as long as its field still exists.
    const fields = new Set(
      data.groups.flatMap((g) => data.events.flatMap((e) => e.ticket_types.map((t) => `${g.id}:${t.id}`))),
    );
    const next = { ...fresh };
    for (const key of Object.keys(prices)) if (fields.has(key) && typed(key) !== (saved[key] ?? '')) next[key] = prices[key];
    saved = fresh;
    prices = next;
    return data;
  };
  let loader = $state<{ reload: () => Promise<void> }>();
  const refresh = async () => loader?.reload();

  async function act(group: number, action: () => Promise<string>) {
    failed[group] = done[group] = '';
    try {
      const message = await action();
      await refresh();
      done[group] = message;
    } catch (e) {
      failed[group] = (e as Error).message;
    }
  }

  const assign = (email: string, group_id: number | null) =>
    api(`/organizers/${app.organizer!.id}/customers`, 'POST', { email, group_id });

  function add(e: SubmitEvent, group: Group) {
    e.preventDefault();
    const email = (emails[group.id] ?? '').trim();
    act(group.id, async () => {
      await assign(email, group.id);
      emails[group.id] = '';
      return `${email} gehört jetzt zur Gruppe.`;
    });
  }

  function savePrices(e: SubmitEvent, group: Group, data: Data) {
    e.preventDefault();
    const tickets = data.events.flatMap((event) => event.ticket_types);
    const changes: [number, number | null][] = [];
    for (const ticket of tickets) {
      const value = typed(`${group.id}:${ticket.id}`);
      const cents = value ? parsePrice(value) : null;
      if (value && cents === null) {
        done[group.id] = '';
        failed[group.id] = `„${value}“ ist kein Preis. Schreiben Sie zum Beispiel 99 oder 99,50.`;
        return;
      }
      const before = group.prices.find((p) => p.ticket_type_id === ticket.id)?.price_cents ?? null;
      if (cents !== before) changes.push([ticket.id, cents]);
    }
    act(group.id, async () => {
      for (const [ticket, price_cents] of changes) await api(`/customer-groups/${group.id}/prices/${ticket}`, 'PUT', { price_cents });
      // Saved now: the fields of this group take what the service says.
      for (const ticket of tickets) delete prices[`${group.id}:${ticket.id}`];
      return 'Preise gespeichert.';
    });
  }

  let formOpen = $state(false);
  let editing = $state<Group | null>(null);
  let name = $state('');
  function edit(group: Group | null) {
    editing = group;
    name = group?.name ?? '';
    formOpen = true;
  }
  async function save() {
    await api(
      editing ? `/customer-groups/${editing.id}` : `/organizers/${app.organizer!.id}/customer-groups`,
      editing ? 'PUT' : 'POST',
      { name },
    );
    await refresh();
  }

  let deleteOpen = $state(false);
  let target = $state<Group | null>(null);
  async function remove() {
    await api(`/customer-groups/${target!.id}`, 'DELETE');
    await refresh();
  }
</script>

<Unsaved {dirty} />

<Page title="Kundengruppen" intro="Für die Personen einer Gruppe gelten im Shop ihre Preise, sobald sie angemeldet sind.">
  {#snippet actions()}
    <Button class="min-h-11" onclick={() => edit(null)}><Plus size={18} aria-hidden="true" />Neue Kundengruppe</Button>
  {/snippet}
  <Load bind:this={loader} {load}>
    {#snippet children(data)}
      {#if data.groups.length === 0}
        <p class="text-muted-foreground">
          Es gibt noch keine Kundengruppe. Legen Sie mit „Neue Kundengruppe“ die erste an, zum Beispiel für Mitglieder.
        </p>
      {/if}
      <ul class="m-0 flex list-none flex-col gap-4 p-0">
        {#each data.groups as group (group.id)}
          <li>
            <Card.Root>
              <Card.Content class="flex flex-col gap-4">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <h2 class="m-0 min-w-0 text-xl font-semibold break-words">{group.name}</h2>
                  <div class="flex flex-wrap gap-2">
                    <Button variant="outline" class="min-h-11" onclick={() => edit(group)} aria-label="Gruppe {group.name} umbenennen">Umbenennen</Button>
                    <Button variant="outline" class="min-h-11 text-destructive" onclick={() => { target = group; deleteOpen = true; }} aria-label="Gruppe {group.name} löschen">Löschen</Button>
                  </div>
                </div>
                {#if failed[group.id]}<Notice kind="error">{failed[group.id]}</Notice>{/if}
                {#if done[group.id]}<Notice kind="success">{done[group.id]}</Notice>{/if}

                <section>
                  <h3 class="m-0 text-base font-semibold">Kunden</h3>
                  {#if group.members.length}
                    <ul class="m-0 list-none p-0">
                      {#each group.members as member (member.email)}
                        <li class="flex flex-wrap items-center justify-between gap-2 border-t py-2 first:border-t-0">
                          <div class="min-w-0 flex-1 basis-48">
                            <p class="m-0 break-words">{member.email}</p>
                            {#if !member.registered}<p class="m-0 text-sm text-muted-foreground">noch nicht angemeldet</p>{/if}
                          </div>
                          <Button variant="outline" class="min-h-11 text-destructive" aria-label="{member.email} aus der Gruppe nehmen"
                            onclick={() => act(group.id, async () => { await assign(member.email, null); return `${member.email} zahlt wieder den normalen Preis.`; })}>Entfernen</Button>
                        </li>
                      {/each}
                    </ul>
                  {:else}
                    <p class="m-0 text-sm text-muted-foreground">Noch niemand.</p>
                  {/if}
                  <form class="mt-2 flex flex-wrap items-end gap-2" onsubmit={(e) => add(e, group)} novalidate>
                    <div class="min-w-0 flex-1 basis-56">
                      <Field id="add-{group.id}" label="E-Mail-Adresse der Person" type="email" autocomplete="off" bind:value={() => emails[group.id] ?? '', (v) => (emails[group.id] = v ?? '')} />
                    </div>
                    <Button type="submit" variant="outline" class="min-h-11">Hinzufügen</Button>
                  </form>
                </section>

                <section>
                  <h3 class="m-0 text-base font-semibold">Preise dieser Gruppe</h3>
                  {#if data.events.length === 0}
                    <p class="m-0 text-sm text-muted-foreground">Preise legen Sie fest, sobald es eine kommende Veranstaltung gibt.</p>
                  {:else}
                    <p class="m-0 mb-2 text-sm text-muted-foreground">Ein leeres Feld heißt: normaler Preis. Bestehende Bestellungen ändern sich nicht.</p>
                    <form class="flex flex-col gap-3" onsubmit={(e) => savePrices(e, group, data)} novalidate>
                      {#each data.events as event (event.id)}
                        <fieldset class="m-0 flex flex-col gap-2 border-0 border-t p-0 pt-2">
                          <legend class="text-sm font-medium break-words">{event.name}, {formatStart(event.starts_at)}</legend>
                          {#each event.ticket_types as ticket (ticket.id)}
                            <div class="flex flex-wrap items-center justify-between gap-2">
                              <label class="min-w-0 flex-1 basis-40 break-words" for="price-{group.id}-{ticket.id}">
                                {ticket.name} <span class="text-sm text-muted-foreground">(sonst {formatPrice(ticket.price_cents)})</span>
                              </label>
                              <span class="flex items-center gap-2">
                                <input id="price-{group.id}-{ticket.id}" class="min-h-11 w-28 rounded-lg border border-input bg-card px-3 text-right tabular-nums" inputmode="decimal" autocomplete="off"
                                  bind:value={() => prices[`${group.id}:${ticket.id}`] ?? '', (v) => (prices[`${group.id}:${ticket.id}`] = v ?? '')} />
                                <span aria-hidden="true">€</span>
                              </span>
                            </div>
                          {/each}
                        </fieldset>
                      {/each}
                      <Button type="submit" class="min-h-11 self-start">Preise speichern</Button>
                    </form>
                  {/if}
                </section>
              </Card.Content>
            </Card.Root>
          </li>
        {/each}
      </ul>
    {/snippet}
  </Load>
</Page>

<FormDialog bind:open={formOpen} title={editing ? 'Gruppe umbenennen' : 'Neue Kundengruppe'} action="Speichern" onsubmit={save}>
  <Field id="customer-group-name" label="Name" autocomplete="off" bind:value={name} />
</FormDialog>

<FormDialog
  bind:open={deleteOpen}
  title="Gruppe „{target?.name}“ löschen?"
  description="Die Kunden bleiben, zahlen aber wieder den normalen Preis."
  action="Gruppe löschen"
  destructive
  onsubmit={remove}
/>
