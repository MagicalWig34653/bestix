<script lang="ts">
  import { KeyRound, Mail } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import { ApiError } from '$lib/api';
  import Notice from '$lib/app/Notice.svelte';
  import { passkeysSupported } from '$lib/passkeys';
  import { buyer } from '$lib/shop/account.svelte';
  import { pageHeading } from '$lib/shop/shop.svelte';
  import Input from '../Input.svelte';

  // `token`: the secret of the link in the sign-in mail, when the page was opened with it.
  let { token = '', base, organizer }: { token?: string; base: string; organizer: string } = $props();

  // The request survives a reload of the tab while the person looks for the mail.
  const STORE = 'bestix-sign-in';
  function stored(): { request: string; email: string } {
    try {
      return JSON.parse(sessionStorage.getItem(STORE) ?? '') as { request: string; email: string };
    } catch {
      return { request: '', email: '' };
    }
  }
  let pending = $state(stored());
  let email = $state('');
  let code = $state('');
  let error = $state('');
  let fieldError = $state('');
  let busy = $state(false);
  // The link no longer works (used or run out): only a new mail helps.
  let spent = $state(false);

  function remember(next: { request: string; email: string }) {
    pending = next;
    try {
      sessionStorage.setItem(STORE, JSON.stringify(next));
    } catch {
      // Without storage a reload starts over.
    }
  }

  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = fieldError = '';
    try {
      await action();
    } catch (e) {
      error = (e as Error).message;
      spent = !!token && e instanceof ApiError && e.status === 400;
    } finally {
      busy = false;
    }
  }

  function done() {
    remember({ request: '', email: '' });
    location.hash = `${base}/account`;
  }

  function ask(e: SubmitEvent) {
    e.preventDefault();
    if (!/^[^\s@]+@[^\s@.]+(\.[^\s@.]+)*\.[^\s@.]{2,}$/.test(email.trim())) {
      fieldError = 'Bitte geben Sie eine E-Mail-Adresse an, zum Beispiel name@example.de.';
      return;
    }
    run(async () => remember({ request: await buyer.requestMail(email.trim()), email: email.trim() }));
  }

  function enter(e: SubmitEvent) {
    e.preventDefault();
    run(async () => {
      await buyer.signInWithCode(pending.request, code);
      done();
    });
  }
</script>

<div class="mx-auto max-w-md">
  <Card.Root>
    <Card.Content class="flex flex-col gap-4">
      <h1 class="m-0 text-2xl font-bold outline-none" use:pageHeading={`Anmelden – ${organizer}`}>
        {token ? 'Anmelden' : pending.request ? 'Schauen Sie in Ihr Postfach' : 'Anmelden'}
      </h1>
      {#if token}
        <p class="m-0">Mit einem Klick sind Sie in Ihrem Konto.</p>
        {#if error}<Notice kind="error">{error}</Notice>{/if}
        {#if spent}
          <Button class="min-h-12 w-full" href="#{base}/account">Neue E-Mail anfordern</Button>
        {:else}
          <Button class="min-h-12 w-full" disabled={busy} {busy} onclick={() => run(async () => { await buyer.signInWithLink(token); done(); })}>Jetzt anmelden</Button>
          {#if error}<a class="inline-flex min-h-11 items-center font-medium" href="#{base}/account">Neue E-Mail anfordern</a>{/if}
        {/if}
      {:else if pending.request}
        <p class="m-0 break-words">
          Wir haben eine E-Mail an <b>{pending.email}</b> geschickt. Tippen Sie dort auf den Link oder geben Sie den Code
          hier ein. Beides gilt 15 Minuten.
        </p>
        <form class="flex flex-col gap-3" onsubmit={enter} novalidate>
          <Input id="sign-in-code" label="Code aus der E-Mail" autocomplete="one-time-code" bind:value={code} />
          {#if error}<Notice kind="error">{error}</Notice>{/if}
          <Button type="submit" class="min-h-12 w-full" disabled={busy || !code.trim()} {busy}>Anmelden</Button>
        </form>
        <Button variant="outline" class="min-h-11" onclick={() => { remember({ request: '', email: '' }); code = ''; error = ''; }}>
          Andere Adresse oder neue E-Mail
        </Button>
      {:else}
        <p class="m-0">
          Ein Passwort brauchen Sie nicht. Wir schicken Ihnen einen Link und einen Code. Beim ersten Mal entsteht dabei
          Ihr Konto, mit allen Bestellungen, die Sie hier schon mit dieser Adresse gemacht haben.
        </p>
        <form class="flex flex-col gap-3" onsubmit={ask} novalidate>
          <Input id="sign-in-email" label="E-Mail" type="email" autocomplete="email" error={fieldError} bind:value={email} />
          {#if error}<Notice kind="error">{error}</Notice>{/if}
          <Button type="submit" class="min-h-12 w-full" disabled={busy} {busy}>
            <Mail size={18} aria-hidden="true" />E-Mail zum Anmelden senden
          </Button>
        </form>
        {#if passkeysSupported()}
          <Button variant="outline" class="min-h-12" disabled={busy} onclick={() => run(async () => { await buyer.signInWithPasskey(); done(); })}>
            <KeyRound size={18} aria-hidden="true" />Mit Passkey anmelden
          </Button>
        {/if}
        <p class="m-0 text-sm text-muted-foreground">
          Ein Konto ist freiwillig. <a href="#{base || '/'}">Karten bestellen geht auch ohne.</a>
        </p>
      {/if}
    </Card.Content>
  </Card.Root>
</div>
