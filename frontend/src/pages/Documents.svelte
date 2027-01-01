<script lang="ts">
  import { Download, Upload } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Label } from '$lib/components/ui/label';
  import Switch from '$lib/components/ui/switch/switch.svelte';
  import { Textarea } from '$lib/components/ui/textarea';
  import { untrack } from 'svelte';
  import { api, apiFile, type ApiError } from '$lib/api';
  import DocumentPreview, { type Page as Sheet } from '$lib/app/DocumentPreview.svelte';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Loading from '$lib/app/Loading.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Unsaved from '$lib/app/Unsaved.svelte';
  import { Skeleton } from '$lib/components/ui/skeleton';
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';

  const KINDS = { invoice: 'Rechnung', ticket: 'Karte', certificate: 'Bescheinigung' } as const;
  type Kind = keyof typeof KINDS;
  interface Design {
    format: string;
    font_id: number;
    color: string;
    title: string;
    text: string;
    footer: string;
    payment_code: boolean;
  }
  interface Font {
    id: number;
    name: string;
  }

  const base = `/organizers/${app.organizer!.id}`;
  let kind = $state<Kind>('invoice');
  let designs = $state<Record<Kind, Design>>();
  let saved = $state<Record<Kind, string>>({ invoice: '', ticket: '', certificate: '' });
  let fonts = $state<Font[]>([]);
  let sheets = $state<Sheet[]>([]);
  /** Fonts the browser has, so a preview is not drawn in a stand-in. */
  let ready = $state<number[]>([]);
  let busy = $state(false);
  let message = $state('');
  let error = $state('');
  let fontError = $state('');
  let uploading = $state(false);
  let removeOpen = $state(false);
  /** What is wrong with the shown design, at its field. */
  let invalid = $state<{ field: string; message: string }>();
  let previewError = $state('');

  const design = $derived(designs?.[kind]);
  // Also the ones that are not shown.
  const open = $derived(designs ? (Object.keys(KINDS) as Kind[]).filter((k) => JSON.stringify(designs![k]) !== saved[k]) : []);
  const changed = $derived(open.includes(kind));
  const chosen = $derived(fonts.find((f) => f.id === design?.font_id));

  async function face(family: string, path: string, weight = '400') {
    const data = await (await apiFile(path)).arrayBuffer();
    document.fonts.add(await new FontFace(family, data, { weight }).load());
  }

  async function load() {
    const data = await api<{ designs: Record<Kind, Design>; fonts: Font[]; placeholders: Record<Kind, string[]> }>(`${base}/documents`);
    await Promise.all([face('bx-regular', '/fonts/regular'), face('bx-regular', '/fonts/bold', '700')]);
    designs = data.designs;
    placeholders = data.placeholders;
    fonts = data.fonts;
    for (const k of Object.keys(KINDS) as Kind[]) saved[k] = JSON.stringify(data.designs[k]);
    return true;
  }

  $effect(() => {
    const id = design?.font_id;
    if (!id || untrack(() => ready.includes(id))) return;
    face(`bx-own-${id}`, `${base}/fonts/${id}`).then(
      () => ready.push(id),
      () => (previewError = 'Die Schrift ließ sich nicht laden.'),
    );
  });

  // The preview follows what is typed; only the newest answer counts.
  let turn = 0;
  $effect(() => {
    if (!design) return;
    const wanted = kind;
    const body = JSON.stringify(design);
    const mine = ++turn;
    const timer = setTimeout(async () => {
      try {
        const answer = await api<{ pages: Sheet[] }>(`${base}/documents/${wanted}/preview`, 'POST', JSON.parse(body));
        if (mine !== turn) return;
        sheets = answer.pages;
        previewError = '';
        invalid = undefined;
      } catch (e) {
        if (mine !== turn) return;
        const { message: sentence, field } = e as ApiError;
        if (field) invalid = { field, message: sentence };
        previewError = field ? 'Das Muster zeigt noch den letzten gültigen Stand.' : sentence;
      }
    }, 250);
    return () => clearTimeout(timer);
  });

  function choose(next: Kind) {
    // Nothing changes, so nothing would draw the cleared sample again.
    if (next === kind) return;
    kind = next;
    sheets = [];
    message = error = fontError = '';
    invalid = undefined;
  }

  async function save(event: Event) {
    event.preventDefault();
    if (busy || !design) return;
    busy = true;
    message = error = '';
    const wanted = kind;
    const body = JSON.stringify(design);
    try {
      await api(`${base}/documents/${wanted}`, 'PUT', JSON.parse(body));
      saved[wanted] = body;
      invalid = undefined;
      message = `${KINDS[wanted]} gespeichert.`;
    } catch (e) {
      const { message: sentence, field } = e as ApiError;
      if (field) invalid = { field, message: sentence };
      error = `Nichts gespeichert. ${sentence}`;
    } finally {
      busy = false;
    }
  }

  async function download() {
    error = '';
    try {
      const file = await apiFile(`${base}/documents/${kind}/pdf`, design);
      const link = document.createElement('a');
      link.href = URL.createObjectURL(await file.blob());
      link.download = `Muster-${KINDS[kind]}.pdf`;
      link.click();
      setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
    } catch (e) {
      error = (e as Error).message;
    }
  }

  const base64 = (file: File) =>
    new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
      reader.onerror = () => reject(new Error('Die Datei ließ sich nicht lesen.'));
      reader.readAsDataURL(file);
    });

  async function upload(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    fontError = '';
    if (file.size > 2 * 1024 * 1024) {
      fontError = 'Die Schriftdatei darf höchstens 2 MB groß sein.';
      return;
    }
    uploading = true;
    const wanted = kind;
    try {
      const name = file.name.replace(/\.(ttf|otf)$/i, '').slice(0, 100);
      const { id } = await api<{ id: number }>(`${base}/fonts`, 'POST', { name, data: await base64(file) });
      fonts = [...fonts, { id, name }].sort((a, b) => a.name.localeCompare(b.name));
      designs![wanted].font_id = id;
    } catch (e) {
      fontError = (e as Error).message;
    } finally {
      uploading = false;
    }
  }

  async function remove() {
    const id = chosen!.id;
    // The shown design may name it without that being saved.
    await api(`${base}/fonts/${id}`, 'DELETE');
    fonts = fonts.filter((f) => f.id !== id);
    for (const d of Object.values(designs!)) if (d.font_id === id) d.font_id = 0;
  }

  const at = (field: string) => (invalid?.field === field ? invalid.message : '');
  let placeholders = $state<Record<Kind, string[]>>();
  const help = $derived(`Platzhalter: ${placeholders?.[kind].map((p) => `{${p}}`).join(', ')}`);
</script>

<Unsaved dirty={() => open.length > 0} />

{#snippet blank()}
  <Skeleton class="mx-auto aspect-[210/297] w-full max-w-[34rem] motion-reduce:animate-none" />
{/snippet}

{#snippet problem(field: string)}
  {#if at(field)}<p id="document-{field}-error" class="m-0 text-sm text-destructive">{at(field)}</p>{/if}
{/snippet}

{#snippet area(field: 'text' | 'footer', label: string, rows: number, help: string)}
  <div class="flex flex-col gap-1.5">
    <Label for="document-{field}">{label}</Label>
    <Textarea id="document-{field}" {rows} aria-invalid={at(field) ? true : undefined} bind:value={design![field]} />
    {@render problem(field)}
    <p class="m-0 text-sm break-words text-muted-foreground">{help}</p>
  </div>
{/snippet}

<Page title="Dokumente" intro="So sehen Rechnung, Karte und Teilnahmebescheinigung aus.">
  <Load {load} rows={3}>
    {#snippet children()}
      <div class="mb-4 flex flex-wrap gap-2" role="group" aria-label="Dokument">
        {#each Object.entries(KINDS) as [value, label] (value)}
          <Button variant={kind === value ? 'default' : 'outline'} class="min-h-11" aria-pressed={kind === value} onclick={() => choose(value as Kind)}>{label}</Button>
        {/each}
      </div>
      {#if design}
        <div class="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.1fr)]">
          <form onsubmit={save} novalidate>
            <Card.Root>
              <Card.Content class="flex flex-col gap-4">
                {#if kind === 'ticket'}
                  <fieldset class="m-0 border-0 p-0">
                    <legend class="mb-1 text-sm font-medium">Format</legend>
                    {#each [['a4_fold', 'A4 zum Falten'], ['a6', 'Kleines Format (A6)']] as [value, label] (value)}
                      <label class="flex min-h-11 items-center gap-3"><input type="radio" class="size-5 accent-primary" name="format" {value} bind:group={design.format} />{label}</label>
                    {/each}
                  </fieldset>
                {/if}
                <div class="flex flex-col gap-1.5">
                  <Label for="document-font">Schrift</Label>
                  <select id="document-font" class="pick-list min-h-11 rounded-lg border border-input bg-card px-3 text-foreground" bind:value={design.font_id}>
                    <option value={0}>Standardschrift</option>
                    {#each fonts as font (font.id)}<option value={font.id}>{font.name}</option>{/each}
                  </select>
                  {@render problem('font_id')}
                  <div class="flex flex-wrap gap-2">
                    <label class="inline-flex min-h-11 cursor-pointer items-center gap-2 rounded-lg border border-input px-3 text-sm font-medium focus-within:ring-3 focus-within:ring-ring/50">
                      <Upload size={16} aria-hidden="true" />{uploading ? 'Wird hochgeladen …' : 'Eigene Schrift hochladen'}
                      <input type="file" class="sr-only" accept=".ttf,.otf" disabled={uploading} onchange={upload} />
                    </label>
                    {#if chosen}
                      <Button type="button" variant="outline" class="min-h-11" onclick={() => (removeOpen = true)}>Schrift entfernen</Button>
                    {/if}
                  </div>
                  {#if fontError}<Notice kind="error">{fontError}</Notice>{/if}
                  <p class="m-0 text-sm text-muted-foreground">TTF oder OTF bis 2 MB. Bitte nur Schriften, die Sie in Dokumente einbetten dürfen.</p>
                </div>
                <div class="flex flex-col gap-1.5">
                  <Label for="document-color">Farbe der Überschriften</Label>
                  <input id="document-color" type="color" class="h-11 w-20 cursor-pointer rounded-lg border border-input bg-card p-1" bind:value={design.color} />
                  {@render problem('color')}
                </div>
                {#if kind !== 'invoice'}
                  <Field id="document-title" label="Überschrift" error={at('title')} autocomplete="off" bind:value={design.title} />
                {/if}
                {@render area('text', kind === 'invoice' ? 'Text über den Positionen' : kind === 'ticket' ? 'Gut zu wissen' : 'Text unter dem Namen', 4, help)}
                {@render area('footer', kind === 'certificate' ? 'Unter der Unterschriftslinie' : 'Fußzeile', 2, kind === 'certificate' ? 'Zum Beispiel Name und Funktion der unterschreibenden Person.' : 'Steht am Ende des Dokuments.')}
                {#if kind === 'invoice'}
                  <div class="flex min-h-11 items-center gap-3">
                    <Switch id="document-code" bind:checked={design.payment_code} />
                    <Label for="document-code">Zahlcode für Banking-Apps drucken</Label>
                  </div>
                  <p class="m-0 text-sm text-muted-foreground">Gilt für Rechnungen ab dem Speichern. Schon ausgestellte bleiben, wie sie sind.</p>
                {:else}
                  <p class="m-0 text-sm text-muted-foreground">
                    {kind === 'ticket' ? 'Karten werden noch nicht verschickt.' : 'Bescheinigungen werden noch nicht ausgestellt.'} Die Gestaltung wird dafür gespeichert.
                  </p>
                {/if}
                {#if error}<Notice kind="error">{error}</Notice>{/if}
                <div class="flex flex-wrap items-center gap-3">
                  <Button type="submit" class="min-h-11" disabled={busy} {busy} failed={!!error} done="Gespeichert">Speichern</Button>
                  <Button type="button" variant="outline" class="min-h-11" onclick={download}><Download size={16} aria-hidden="true" />Muster als PDF</Button>
                  {#if changed}
                    <span class="text-sm text-muted-foreground">Noch nicht gespeichert.</span>
                  {:else if message}
                    <Notice kind="success" class="py-2">{message}</Notice>
                  {/if}
                  {#each open.filter((k) => k !== kind) as k (k)}
                    <span class="text-sm text-muted-foreground">{KINDS[k]} ist noch nicht gespeichert.</span>
                  {/each}
                </div>
              </Card.Content>
            </Card.Root>
          </form>
          <section aria-label="Muster" class="min-w-0">
            <h2 class="m-0 mb-1 text-lg font-semibold">Muster</h2>
            <p class="m-0 mb-3 text-sm text-muted-foreground">Mit Beispielnamen{kind === 'invoice' ? ' und Beispielbetrag' : ''} und Ihrer nächsten Veranstaltung.</p>
            {#if previewError}<Notice kind="warning" class="mb-3">{previewError}</Notice>{/if}
            {#if sheets.length && (!design.font_id || ready.includes(design.font_id))}
              <DocumentPreview pages={sheets} ownFont="bx-own-{design.font_id}" label="Muster {KINDS[kind]}" />
            {:else if !previewError}
              <Loading shape={blank} />
            {/if}
          </section>
        </div>
      {/if}
    {/snippet}
  </Load>
</Page>

<FormDialog bind:open={removeOpen} title="Schrift „{chosen?.name}“ entfernen?" description="Schon ausgestellte Rechnungen behalten sie." action="Schrift entfernen" destructive onsubmit={remove} />
