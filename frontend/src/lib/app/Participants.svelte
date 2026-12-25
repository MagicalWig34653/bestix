<script lang="ts">
  import { Send } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { Label } from '$lib/components/ui/label';
  import { Textarea } from '$lib/components/ui/textarea';
  import { api } from '$lib/api';
  import FormDialog from './FormDialog.svelte';
  import Load from './Load.svelte';
  import Notice from './Notice.svelte';

  // One mail to everyone with a place at a published event.
  let { event }: { event: number } = $props();

  let open = $state(false);
  let kind = $state('message');
  let message = $state('');
  let sent = $state('');

  const load = () => api<{ configured: boolean; recipients: number }>(`/events/${event}/mails`);
  const people = (n: number) => (n === 1 ? '1 Person' : `${n} Personen`);

  async function send() {
    const answer = await api<{ recipients: number }>(`/events/${event}/mails`, 'POST', { kind, message });
    sent = `Die Mail geht an ${people(answer.recipients)}.`;
    message = '';
  }
</script>

<Card.Root class="mb-4">
  <Card.Content class="flex flex-col gap-3">
    <h2 class="m-0 text-lg font-semibold">Teilnehmer benachrichtigen</h2>
    <Load {load} rows={1}>
      {#snippet children(info)}
        <p class="m-0 text-muted-foreground">
          {info.recipients === 0
            ? 'Noch hat niemand bestellt.'
            : `${people(info.recipients)} mit reservierten oder bezahlten Plätzen.`}
        </p>
        {#if !info.configured}
          <Notice kind="warning">Auf diesem Server ist kein Mailversand eingerichtet.</Notice>
        {/if}
        {#if sent}<Notice kind="success">{sent}</Notice>{/if}
        <Button variant="outline" class="min-h-11 self-start" disabled={!info.configured || info.recipients === 0} onclick={() => ((sent = ''), (open = true))}>
          <Send size={18} aria-hidden="true" />Nachricht an alle
        </Button>
      {/snippet}
    </Load>
  </Card.Content>
</Card.Root>

<FormDialog
  bind:open
  title="Nachricht an alle"
  description="Jede Person bekommt eine Mail. Versendet ist versendet."
  action="Jetzt senden"
  onsubmit={send}
>
  <div class="flex flex-col gap-1.5">
    <Label for="message-kind">Worum geht es?</Label>
    <select id="message-kind" class="pick-list min-h-11 w-full rounded-lg border border-input bg-card px-2 text-base text-foreground md:text-sm" bind:value={kind}>
      <option value="message">Eine Nachricht</option>
      <option value="changed">Änderung der Veranstaltung</option>
      <option value="called_off">Absage der Veranstaltung</option>
    </select>
  </div>
  {#if kind !== 'message'}
    <Notice kind="warning">
      {kind === 'called_off'
        ? 'Es wird nur die Mail verschickt: Bestellungen bleiben bestehen, und der Shop verkauft weiter.'
        : 'Es wird nur die Mail verschickt: Die Angaben im Shop ändern sich dadurch nicht.'}
    </Notice>
  {/if}
  <div class="flex flex-col gap-1.5">
    <Label for="message-text">Ihre Nachricht</Label>
    <Textarea id="message-text" rows={5} maxlength={2000} bind:value={message} />
  </div>
</FormDialog>
