<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Label } from '$lib/components/ui/label';
  import { api, type Group, type Right } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';

  const load = async () => {
    organizers = await api<{ id: number; name: string }[]>('/organizers/all');
    const offered = await api<Right[]>('/rights');
    organizerRights = offered.filter((r) => r.organizer).map((r) => r.id);
    return { groups: await api<Group[]>('/groups'), rights: offered };
  };
  let organizers = $state<{ id: number; name: string }[]>([]);
  // 0: applies everywhere.
  let scope = $state(0);

  let editing = $state<Group | null>(null);
  let formOpen = $state(false);
  let deleteOpen = $state(false);
  let target = $state<Group | null>(null);
  let name = $state('');
  let rights = $state<string[]>([]);
  let loader = $state<{ reload: () => Promise<void> }>();
  const refresh = async () => loader?.reload();

  function edit(group: Group | null) {
    editing = group;
    name = group?.name ?? '';
    rights = [...(group?.rights ?? [])];
    scope = group?.organizer_id ?? 0;
    formOpen = true;
  }

  let organizerRights: string[] = [];

  async function save() {
    await api(editing ? `/groups/${editing.id}` : '/groups', editing ? 'PUT' : 'POST', {
      name,
      rights: scope ? rights.filter((r) => organizerRights.includes(r)) : rights,
      organizer_id: scope || null,
    });
    await refresh();
  }

  async function remove() {
    await api(`/groups/${target!.id}`, 'DELETE');
    await refresh();
  }

  const members = (n: number) => (n === 1 ? '1 Person' : `${n} Personen`);
</script>

<Page title="Gruppen" intro="Eine Gruppe bündelt Rechte. Wer in mehreren ist, darf alles zusammen.">
  {#snippet actions()}
    <Button class="min-h-11" onclick={() => edit(null)}><Plus size={18} aria-hidden="true" />Neue Gruppe</Button>
  {/snippet}
  <Load bind:this={loader} {load}>
    {#snippet children(data)}
      {#if data.groups.length === 0}
        <p class="text-muted-foreground">Es gibt noch keine Gruppe. Legen Sie mit „Neue Gruppe“ die erste an.</p>
      {/if}
      <ul class="m-0 flex list-none flex-col gap-3 p-0">
        {#each data.groups as group (group.id)}
          <li>
            <Card.Root>
              <Card.Content class="flex flex-wrap items-center gap-3">
                <div class="min-w-0 flex-1 basis-56">
                  <h2 class="m-0 text-base font-semibold break-words">{group.name}</h2>
                  <p class="m-0 text-sm text-muted-foreground">
                    {members(group.members)}{#if group.organizer_name}
                      · nur bei {group.organizer_name}{/if}
                  </p>
                  <p class="m-0 text-sm text-muted-foreground">
                    {data.rights.filter((r) => group.rights.includes(r.id)).map((r) => r.label).join(', ') || 'Keine besonderen Rechte'}
                  </p>
                </div>
                <div class="flex gap-2">
                  <Button variant="outline" class="min-h-11" onclick={() => edit(group)}>Bearbeiten</Button>
                  <Button
                    variant="outline"
                    class="min-h-11"
                    onclick={() => {
                      target = group;
                      deleteOpen = true;
                    }}>Löschen</Button
                  >
                </div>
              </Card.Content>
            </Card.Root>
          </li>
        {/each}
      </ul>

      <FormDialog bind:open={formOpen} title={editing ? 'Gruppe bearbeiten' : 'Neue Gruppe'} action="Speichern" onsubmit={save}>
        <Field id="group-name" label="Name" autocomplete="off" bind:value={name} />
        {#if !editing && organizers.length > 1}
          <div class="flex flex-col gap-1.5">
            <Label for="group-scope">Gilt für</Label>
            <select id="group-scope" class="pick-list min-h-11 rounded-lg border border-input bg-card px-3 text-foreground" bind:value={scope}>
              <option value={0}>alle Veranstalter</option>
              {#each organizers as o (o.id)}<option value={o.id}>nur {o.name}</option>{/each}
            </select>
          </div>
        {/if}
        <fieldset class="m-0 border-0 p-0">
          <legend class="mb-2 text-sm font-medium">Rechte</legend>
          {#each data.rights.filter((r) => !scope || r.organizer) as right (right.id)}
            <div class="flex min-h-11 items-center gap-3">
              <Checkbox
                id="right-{right.id}"
                checked={rights.includes(right.id)}
                onCheckedChange={(on) => (rights = on ? [...rights, right.id] : rights.filter((r) => r !== right.id))}
              />
              <Label for="right-{right.id}">{right.label}</Label>
            </div>
          {/each}
        </fieldset>
      </FormDialog>
    {/snippet}
  </Load>
</Page>

<FormDialog
  bind:open={deleteOpen}
  title="Gruppe „{target?.name}“ löschen?"
  description="Die Personen bleiben, verlieren aber die Rechte dieser Gruppe."
  action="Gruppe löschen"
  destructive
  onsubmit={remove}
/>
