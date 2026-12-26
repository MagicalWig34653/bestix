<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import Switch from '$lib/components/ui/switch/switch.svelte';
  import { Checkbox } from '$lib/components/ui/checkbox';
  import { Label } from '$lib/components/ui/label';
  import { api, type Group, type User } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Page from '$lib/app/Page.svelte';
  import SecretDialog from '$lib/app/SecretDialog.svelte';
  import { app } from '$lib/app/state.svelte';

  const load = async () => ({ users: await api<User[]>('/users'), groups: await api<Group[]>('/groups') });

  let editing = $state<User | null>(null);
  let formOpen = $state(false);
  let deleteOpen = $state(false);
  let linkOpen = $state(false);
  let target = $state<User | null>(null);
  let email = $state('');
  let name = $state('');
  let groupIds = $state<number[]>([]);
  let disabled = $state(false);
  let link = $state('');
  let loader = $state<{ reload: () => Promise<void> }>();
  const refresh = async () => loader?.reload();

  function edit(user: User | null) {
    editing = user;
    email = user?.email ?? '';
    name = user?.name ?? '';
    groupIds = [...(user?.group_ids ?? [])];
    disabled = user?.disabled ?? false;
    formOpen = true;
  }

  async function save() {
    if (editing) {
      await api(`/users/${editing.id}`, 'PUT', { email, name, disabled, group_ids: groupIds });
    } else {
      const created = await api<{ link: string }>('/users', 'POST', { email, name, group_ids: groupIds });
      link = created.link;
    }
    await refresh();
  }

  async function remove() {
    await api(`/users/${target!.id}`, 'DELETE');
    await refresh();
  }

  async function newLink() {
    link = (await api<{ link: string }>(`/users/${target!.id}/password-link`, 'POST')).link;
  }

  // Every organizer brings groups of the same names; then the name alone does not say which one is meant.
  const groupLabel = (group: Group, groups: Group[]) =>
    group.organizer_name && groups.some((g) => g.id !== group.id && g.name === group.name)
      ? `${group.name} (${group.organizer_name})`
      : group.name;
  const groupNames = (user: User, groups: Group[]) =>
    groups.filter((g) => user.group_ids.includes(g.id)).map((g) => groupLabel(g, groups)).join(', ') || 'Keine Gruppe';
</script>

<Page title="Personen" intro="Wer sich anmelden darf. Rechte kommen über Gruppen.">
  {#snippet actions()}
    <Button class="min-h-11" onclick={() => edit(null)}><Plus size={18} aria-hidden="true" />Person einladen</Button>
  {/snippet}
  <Load bind:this={loader} {load}>
    {#snippet children(data)}
      <ul class="m-0 flex list-none flex-col gap-3 p-0">
        {#each data.users as user (user.id)}
          <li>
            <Card.Root>
              <Card.Content class="flex flex-wrap items-center gap-3">
                <div class="min-w-0 flex-1 basis-56">
                  <h2 class="m-0 text-base font-semibold break-words">
                    {user.name}{#if user.id === app.me?.id}{' '}<span class="font-normal text-muted-foreground">(Sie)</span>{/if}
                  </h2>
                  <p class="m-0 text-sm break-all text-muted-foreground">{user.email}</p>
                  <p class="m-0 text-sm text-muted-foreground">{groupNames(user, data.groups)}</p>
                  {#if user.disabled}<p class="m-0 text-sm font-semibold text-destructive">Gesperrt</p>
                  {:else if !user.has_password}<p class="m-0 text-sm font-semibold">Eingeladen, noch kein Passwort</p>{/if}
                </div>
                <div class="flex flex-wrap gap-2">
                  <Button variant="outline" class="min-h-11" onclick={() => edit(user)}>Bearbeiten</Button>
                  {#if user.id !== app.me?.id}
                    {#if !user.disabled}
                      <Button
                        variant="outline"
                        class="min-h-11"
                        onclick={() => {
                          target = user;
                          linkOpen = true;
                        }}>Neuer Passwort-Link</Button
                      >
                    {/if}
                    <Button
                      variant="outline"
                      class="min-h-11 text-destructive"
                      onclick={() => {
                        target = user;
                        deleteOpen = true;
                      }}>Löschen</Button
                    >
                  {/if}
                </div>
              </Card.Content>
            </Card.Root>
          </li>
        {/each}
      </ul>

      <FormDialog
        bind:open={formOpen}
        title={editing ? 'Person bearbeiten' : 'Person einladen'}
        description={editing ? '' : 'Danach erhalten Sie einen Link, den Sie der Person selbst geben.'}
        action={editing ? 'Speichern' : 'Einladen'}
        onsubmit={save}
      >
        <Field id="person-name" label="Name" autocomplete="off" bind:value={name} />
        <Field id="person-email" label="E-Mail-Adresse" type="email" autocomplete="off" bind:value={email} />
        <fieldset class="m-0 border-0 p-0">
          <legend class="mb-2 text-sm font-medium">Gruppen</legend>
          {#each data.groups as group (group.id)}
            <div class="flex min-h-11 items-center gap-3">
              <Checkbox
                id="group-{group.id}"
                checked={groupIds.includes(group.id)}
                onCheckedChange={(on) => (groupIds = on ? [...groupIds, group.id] : groupIds.filter((g) => g !== group.id))}
              />
              <Label for="group-{group.id}">{groupLabel(group, data.groups)}</Label>
            </div>
          {/each}
        </fieldset>
        {#if editing && editing.id !== app.me?.id}
          <div class="flex min-h-11 items-center gap-3">
            <Switch id="person-disabled" bind:checked={disabled} />
            <Label for="person-disabled">Gesperrt (kann sich nicht anmelden)</Label>
          </div>
        {/if}
      </FormDialog>
    {/snippet}
  </Load>
</Page>

<FormDialog
  bind:open={deleteOpen}
  title="{target?.name} löschen?"
  description="Die Person kann sich danach nicht mehr anmelden, ihr Konto und ihre Assistenten-Zugänge sind weg. Das lässt sich nicht rückgängig machen."
  action="Endgültig löschen"
  destructive
  onsubmit={remove}
/>
<FormDialog
  bind:open={linkOpen}
  title="Neuen Passwort-Link für {target?.name} erstellen?"
  description="Frühere Links gelten dann nicht mehr."
  action="Link erstellen"
  onsubmit={newLink}
/>
<SecretDialog
  bind:value={link}
  title="Link zum Festlegen des Passworts"
  description="Geben Sie diesen Link nur der eingeladenen Person. Er gilt einmal und 7 Tage lang und wird hier nicht noch einmal angezeigt."
/>
