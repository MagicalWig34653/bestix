<script lang="ts">
  import { CircleCheck, CircleX, ExternalLink } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { api } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';

  // An organizer's shop: own domain with its state, legal links, and what invoices state.
  let { id, title, invalid }: { id: number; title: string; invalid?: { field: string; message: string } } = $props();

  interface Finding {
    ok: boolean;
    message: string;
  }
  const fields = ['shop_domain', 'imprint_url', 'privacy_url', 'address', 'postal_code', 'city', 'tax_number', 'iban', 'bic', 'contact_name', 'contact_phone', 'contact_email'] as const;
  type Name = (typeof fields)[number];

  let values = $state(Object.fromEntries(fields.map((f) => [f, ''])) as Record<Name, string>);
  let url = $state('');
  let warnings = $state<string[]>([]);
  let loaded = false;
  /** The values as last read or saved. */
  let kept = '';
  let savedDomain = $state('');
  let error = $state('');
  let checking = $state(false);
  let findings = $state<{ label: string; finding: Finding }[]>([]);

  async function load() {
    const view = await api<Record<string, string> & { warnings: string[] }>(`/organizers/${id}/shop`);
    for (const f of fields) values[f] = view[f];
    url = view.shop_url;
    warnings = view.warnings;
    loaded = true;
    kept = JSON.stringify(values);
    savedDomain = view.shop_domain;
    return true;
  }

  /** Saved with the rest of the settings page. Nothing for a shop that could not be loaded: its empty
      fields would overwrite what is stored. */
  export function changes() {
    findings = [];
    return loaded ? { ...values } : undefined;
  }

  /** Whether something typed here is not stored yet. */
  export function dirty() {
    return loaded && JSON.stringify(values) !== kept;
  }

  /** What was sent is stored now. */
  export function keep(sent: Record<Name, string> | undefined) {
    if (sent) kept = JSON.stringify(sent);
  }

  /** Shows what is stored now. */
  export async function reload() {
    if (loaded) await load();
  }

  /** The label of a field, for the summary next to the save button. */
  export function labelOf(field: string) {
    return groups.flatMap((g) => g.rows).find(([name]) => name === field)?.[1];
  }

  async function check() {
    error = '';
    findings = [];
    checking = true;
    try {
      const r = await api<{ dns: Finding; certificate: Finding; reachable: Finding }>(`/organizers/${id}/shop/check`, 'POST', {});
      findings = [
        { label: 'Domain (DNS)', finding: r.dns },
        { label: 'Zertifikat', finding: r.certificate },
        { label: 'Erreichbarkeit', finding: r.reachable },
      ];
    } catch (e) {
      error = (e as Error).message;
    } finally {
      checking = false;
    }
  }

  const groups: { heading: string; rows: [Name, string, string?][] }[] = [
    {
      heading: 'Adresse des Shops',
      rows: [['shop_domain', 'Eigene Domain', 'Zum Beispiel tickets.example.de. Leer: der Shop ist nur unter der Adresse der Verwaltung erreichbar.']],
    },
    {
      heading: 'Rechtliches',
      rows: [
        ['imprint_url', 'Link zum Impressum'],
        ['privacy_url', 'Link zur Datenschutzerklärung'],
      ],
    },
    {
      heading: 'Angaben auf der Rechnung',
      rows: [
        ['address', 'Straße und Hausnummer'],
        ['postal_code', 'Postleitzahl'],
        ['city', 'Ort'],
        ['tax_number', 'Steuernummer oder USt-IdNr.'],
        ['iban', 'IBAN'],
        ['bic', 'BIC', 'Darf leer bleiben.'],
        ['contact_name', 'Ansprechperson'],
        ['contact_phone', 'Telefon'],
        ['contact_email', 'E-Mail für Rückfragen'],
      ],
    },
  ];
</script>

<Card.Root class="mt-4">
  <Card.Content>
    <h2 class="m-0 mb-3 text-lg font-semibold">{title}</h2>
    <Load {load}>
      {#snippet children()}
        {#each warnings as warning (warning)}
          <Notice kind="warning" class="mb-4">{warning}</Notice>
        {/each}
        <div class="flex flex-col gap-4">
          {#each groups as group (group.heading)}
            <fieldset class="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
              <legend class="mb-2 p-0 font-semibold">{group.heading}</legend>
              {#each group.rows as [name, label, help] (name)}
                <Field id="shop-{id}-{name}" {label} help={help ?? ''} error={invalid?.field === name ? invalid.message : ''} autocomplete="off" bind:value={values[name]} />
              {/each}
              {#if group.heading === 'Adresse des Shops'}
                <div class="flex flex-wrap gap-3">
                  <Button variant="outline" class="min-h-11" href={url} target="_blank" rel="noopener">
                    <ExternalLink size={18} aria-hidden="true" />Shop öffnen
                  </Button>
                  {#if savedDomain}
                    <Button type="button" variant="outline" class="min-h-11" disabled={checking} onclick={check}>
                      {checking ? 'Wird geprüft …' : 'Domain prüfen'}
                    </Button>
                  {/if}
                </div>
                {#if findings.length}
                  <ul class="m-0 list-none p-0" aria-label="Zustand der Domain">
                    {#each findings as f (f.label)}
                      <li class="flex items-start gap-3 py-1">
                        {#if f.finding.ok}
                          <CircleCheck class="mt-1 shrink-0 text-success" size={20} aria-label="in Ordnung" />
                        {:else}
                          <CircleX class="mt-1 shrink-0 text-destructive" size={20} aria-label="fehlt" />
                        {/if}
                        <span class="min-w-0 break-words"><b>{f.label}:</b> {f.finding.message}</span>
                      </li>
                    {/each}
                  </ul>
                {/if}
              {/if}
            </fieldset>
          {/each}
          {#if error}<Notice kind="error">{error}</Notice>{/if}
        </div>
      {/snippet}
    </Load>
  </Card.Content>
</Card.Root>
