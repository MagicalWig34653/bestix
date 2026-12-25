<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import { api } from '$lib/api';
  import AuthFrame from '$lib/app/AuthFrame.svelte';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { app } from '$lib/app/state.svelte';

  // Where an assistant sends the browser to ask for access; the query is the one it came with.
  let { query }: { query: string } = $props();
  const request = $derived(Object.fromEntries(new URLSearchParams(query)));
  const load = () => api<{ client_name: string; host: string }>(`/oauth/request?${query}`);

  let busy = $state<boolean | null>(null);
  let error = $state('');

  async function answer(allow: boolean) {
    busy = allow;
    error = '';
    try {
      const { redirect } = await api<{ redirect: string }>('/oauth/consent', 'POST', { request, allow });
      location.assign(redirect);
    } catch (e) {
      error = (e as Error).message;
      busy = null;
    }
  }
</script>

<AuthFrame title="Assistent verbinden">
  <Load {load} rows={2}>
    {#snippet missing()}
      <Notice kind="warning">
        Diese Anfrage gehört zu keinem bekannten Assistenten. Bitte beginnen Sie die Verbindung im Assistenten neu.
      </Notice>
    {/snippet}
    {#snippet children(asked)}
      <div class="flex flex-col gap-4">
        <p class="m-0 break-words">
          <strong>{asked.client_name}</strong> möchte in Ihrem Namen arbeiten, mit genau Ihren Rechten.
        </p>
        <p class="m-0 text-sm break-words text-muted-foreground">
          Angemeldet als {app.me?.name} ({app.me?.email}). Nach Ihrer Antwort geht es zurück zu
          <strong class="text-foreground">{asked.host}</strong>.
        </p>
        <p class="m-0 text-sm text-muted-foreground">
          Den Namen hat der Assistent selbst angegeben. Erlauben Sie nur, wenn Sie die Verbindung gerade selbst begonnen
          haben. Entziehen können Sie sie jederzeit unter „Assistent“.
        </p>
        {#if error}<Notice kind="error">{error}</Notice>{/if}
        <Button class="min-h-11" disabled={busy !== null} busy={busy === true} failed={!!error} onclick={() => answer(true)}>Erlauben</Button>
        <Button variant="outline" class="min-h-11" disabled={busy !== null} busy={busy === false} failed={!!error} onclick={() => answer(false)}>Ablehnen</Button>
      </div>
    {/snippet}
  </Load>
  <p class="m-0 mt-2 text-sm"><a class="inline-flex min-h-11 items-center" href="#/">Zur Übersicht</a></p>
</AuthFrame>
