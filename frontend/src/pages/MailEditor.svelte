<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Label } from '$lib/components/ui/label';
  import { Textarea } from '$lib/components/ui/textarea';
  import { api, ApiError, type Mails } from '$lib/api';
  import Field from '$lib/app/Field.svelte';
  import FormDialog from '$lib/app/FormDialog.svelte';
  import Load from '$lib/app/Load.svelte';
  import Loading from '$lib/app/Loading.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import Unsaved from '$lib/app/Unsaved.svelte';
  import { Skeleton } from '$lib/components/ui/skeleton';

  // The wording of one organizer's mails: choose one, write, see it, save.
  let { organizer }: { organizer: number } = $props();

  let mails = $state<Mails | null>(null);
  let kind = $state('order');
  /** What is written but not saved, kept while looking at another mail. */
  let drafts = $state<Record<string, { subject: string; body: string }>>({});
  let preview = $state<{ subject: string; html: string } | null>(null);
  let rejected = $state<{ field: string; message: string } | null>(null);
  let error = $state('');
  let saved = $state('');
  let busy = $state(false);
  let resetOpen = $state(false);
  let height = $state(480);

  const current = $derived(mails?.templates.find((t) => t.kind === kind));
  const draft = $derived(drafts[kind]);
  // Every mail with a draft of its own, not only the shown one.
  const open = $derived(
    (mails?.templates ?? []).filter((t) => drafts[t.kind] && (drafts[t.kind].subject !== t.subject || drafts[t.kind].body !== t.body)),
  );
  const unsaved = $derived(open.some((t) => t.kind === kind));

  /** `stored`: the mail whose draft gives way to what is stored now. */
  async function load(stored = '') {
    mails = await api<Mails>(`/organizers/${organizer}/mails`);
    for (const t of mails.templates) {
      if (t.kind === stored || !drafts[t.kind]) drafts[t.kind] = { subject: t.subject, body: t.body };
    }
    return true;
  }

  // The preview follows the text, a moment after the last key.
  let asked = 0;
  $effect(() => {
    if (!draft) return;
    const path = `/organizers/${organizer}/mails/${kind}/preview`;
    const body = { subject: draft.subject, body: draft.body };
    const number = ++asked;
    const timer = setTimeout(async () => {
      try {
        const answer = await api<{ subject: string; html: string }>(path, 'POST', body);
        if (number !== asked) return;
        preview = answer;
        rejected = null;
      } catch (e) {
        if (number !== asked) return;
        reject(e);
      }
    }, 300);
    return () => clearTimeout(timer);
  });

  function reject(e: unknown) {
    if (e instanceof ApiError && e.field) rejected = { field: e.field, message: e.message };
    else error = (e as Error).message;
  }

  function choose(value: string) {
    kind = value;
    preview = null;
    rejected = null;
    error = saved = '';
  }

  async function save(event: Event) {
    event.preventDefault();
    error = saved = '';
    busy = true;
    try {
      await api(`/organizers/${organizer}/mails/${kind}`, 'PUT', draft);
      await load(kind);
      rejected = null;
      saved = 'Gespeichert.';
    } catch (e) {
      reject(e);
    } finally {
      busy = false;
    }
  }

  async function reset() {
    await api(`/organizers/${organizer}/mails/${kind}`, 'DELETE');
    await load(kind);
    rejected = null;
    saved = 'Der Standardtext gilt wieder.';
  }
</script>

<Unsaved dirty={() => open.length > 0} />

{#snippet blank()}
  <Skeleton class="h-5 w-2/3 motion-reduce:animate-none" />
  <Skeleton class="h-24 w-full motion-reduce:animate-none" />
  <Skeleton class="h-48 w-full motion-reduce:animate-none" />
{/snippet}

<Load load={() => load()}>
  {#snippet children()}
    {#if mails && current && draft}
      {#if !mails.configured}
        <Notice kind="warning" title="Es werden noch keine Mails verschickt" class="mb-4">
          Auf diesem Server ist kein Mailversand eingerichtet. Die Texte können Sie schon jetzt festlegen.
        </Notice>
      {/if}
      {#if mails.failed}
        <Notice kind="warning" class="mb-4">
          {mails.failed === 1 ? 'Eine Mail ließ' : `${mails.failed} Mails ließen`} sich in den letzten sieben Tagen nicht zustellen.
        </Notice>
      {/if}
      <div class="grid items-start gap-4 lg:grid-cols-2">
        <Card.Root>
          <Card.Content>
            <form class="flex flex-col gap-4" onsubmit={save} novalidate>
              <div class="flex flex-col gap-1.5">
                <Label for="mail-kind">Welche Mail</Label>
                <select
                  id="mail-kind"
                  class="pick-list min-h-11 w-full min-w-0 rounded-lg border border-input bg-card px-2 text-base text-foreground md:text-sm"
                  value={kind}
                  onchange={(e) => choose(e.currentTarget.value)}
                >
                  {#each mails.templates as t (t.kind)}
                    <option value={t.kind}>{t.label}{t.changed ? ' (angepasst)' : ''}</option>
                  {/each}
                </select>
                <p class="m-0 text-sm text-muted-foreground">{current.when}</p>
              </div>
              <Field id="mail-subject" label="Betreff" autocomplete="off" error={rejected?.field === 'subject' ? rejected.message : ''} bind:value={draft.subject} />
              <div class="flex flex-col gap-1.5">
                <Label for="mail-body">Text</Label>
                <Textarea id="mail-body" rows={12} aria-invalid={rejected?.field === 'body' ? true : undefined} aria-describedby="mail-body-help" bind:value={draft.body} />
                {#if rejected?.field === 'body'}<p class="m-0 text-sm text-destructive" role="alert">{rejected.message}</p>{/if}
                <p id="mail-body-help" class="m-0 text-sm break-words text-muted-foreground">
                  Platzhalter, die beim Senden ausgefüllt werden: {current.placeholders.map((p) => `{${p}}`).join(' ')}
                </p>
              </div>
              {#if error}<Notice kind="error">{error}</Notice>{/if}
              {#if saved && !unsaved}<Notice kind="success">{saved}</Notice>{/if}
              {#each open as t (t.kind)}
                <p class="m-0 text-sm font-medium">„{t.label}“ ist noch nicht gespeichert.</p>
              {/each}
              <div class="flex flex-wrap gap-3">
                <Button type="submit" class="min-h-11" disabled={busy} {busy}>Speichern</Button>
                {#if current.changed}
                  <Button type="button" variant="outline" class="min-h-11" onclick={() => (resetOpen = true)}>Standardtext wiederherstellen</Button>
                {/if}
              </div>
            </form>
          </Card.Content>
        </Card.Root>
        <Card.Root>
          <Card.Content class="flex flex-col gap-3" role="region" aria-label="Vorschau mit Beispieldaten">
            <h2 class="m-0 text-lg font-semibold">Vorschau mit Beispieldaten</h2>
            {#if preview}
              <p class="m-0 break-words"><span class="text-muted-foreground">Betreff:</span> <b>{preview.subject}</b></p>
              <!-- No scripts run in the frame; the same origin is only for measuring its height. -->
              <iframe
                title="Vorschau der Mail"
                class="w-full rounded-lg border"
                style="height:{height}px"
                sandbox="allow-same-origin"
                srcdoc={preview.html}
                onload={(e) => (height = (e.currentTarget as HTMLIFrameElement).contentDocument!.documentElement.offsetHeight + 2)}
              ></iframe>
            {:else if rejected}
              <p class="m-0 text-muted-foreground">Bitte erst den Hinweis am Text beheben.</p>
            {:else if error}
              <p class="m-0 text-muted-foreground">Die Vorschau ließ sich nicht zeigen.</p>
            {:else}
              <Loading shape={blank} />
            {/if}
          </Card.Content>
        </Card.Root>
      </div>
    {/if}
  {/snippet}
</Load>

<FormDialog
  bind:open={resetOpen}
  title="Standardtext wiederherstellen?"
  description="Ihr eigener Betreff und Text für „{current?.label}“ werden gelöscht."
  action="Wiederherstellen"
  destructive
  onsubmit={reset}
/>
