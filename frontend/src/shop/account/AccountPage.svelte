<script lang="ts">
  import { Button } from '$lib/components/ui/button';
  import * as Card from '$lib/components/ui/card';
  import Load from '$lib/app/Load.svelte';
  import Notice from '$lib/app/Notice.svelte';
  import { buyer } from '$lib/shop/account.svelte';
  import { pageHeading } from '$lib/shop/shop.svelte';
  import Companies from './Companies.svelte';
  import Data from './Data.svelte';
  import Orders from './Orders.svelte';
  import SignIn from './SignIn.svelte';

  // `path`: the route below the shop, "/account…".
  let { path, base, organizer }: { path: string; base: string; organizer: string } = $props();

  const token = $derived(path.match(/^\/account\/login\/([\w-]+)$/)?.[1] ?? '');
  const tabs = [
    { route: '/account', title: 'Bestellungen' },
    { route: '/account/data', title: 'Meine Daten' },
    { route: '/account/company', title: 'Firma' },
  ];
  const current = $derived(tabs.find((t) => t.route === path) ?? tabs[0]);
  let error = $state('');
  async function signOut() {
    error = '';
    try {
      await buyer.signOut();
      location.hash = base || '/';
    } catch (e) {
      error = (e as Error).message;
    }
  }
</script>

{#if token}
  <SignIn {token} {base} {organizer} />
{:else if !buyer.known}
  <!-- The question who is signed in failed or is still open: a placeholder, or the reason with a second try. -->
  <div class="mx-auto max-w-2xl"><Load load={() => buyer.load(buyer.organizer)}>{#snippet children()}{/snippet}</Load></div>
{:else if !buyer.account}
  <SignIn {base} {organizer} />
{:else}
  <div class="mx-auto max-w-2xl">
    <div class="mb-3 flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <h1 class="m-0 text-3xl font-extrabold outline-none" use:pageHeading={`Mein Konto – ${organizer}`}>Mein Konto</h1>
        <p class="m-0 break-words text-muted-foreground">
          {buyer.account.email}{#if buyer.account.group}{` · ${buyer.account.group}`}{/if}
        </p>
      </div>
      <Button variant="outline" class="min-h-11" onclick={signOut}>Abmelden</Button>
    </div>
    {#if error}<Notice kind="error" class="mb-4">{error}</Notice>{/if}
    <nav class="mb-4 flex flex-wrap gap-2" aria-label="Mein Konto">
      {#each tabs as tab (tab.route)}
        <Button
          variant={current.route === tab.route ? 'default' : 'outline'}
          class="min-h-11"
          href="#{base}{tab.route}"
          aria-current={current.route === tab.route ? 'page' : undefined}>{tab.title}</Button
        >
      {/each}
    </nav>
    {#if current.route !== '/account/company'}
      {#each buyer.account.companies.filter((c) => c.role === 'invited') as company (company.id)}
        <Card.Root class="mb-4">
          <Card.Content class="flex flex-col items-start gap-1">
            <p class="m-0 break-words"><b>{company.name} lädt Sie ein</b>, für die Firma mitzubestellen.</p>
            <a class="inline-flex min-h-11 items-center font-medium" href="#{base}/account/company">Einladung ansehen</a>
          </Card.Content>
        </Card.Root>
      {/each}
    {/if}
    {#key current.route}
      {#if current.route === '/account/data'}
        <Data account={buyer.account} {organizer} {base} />
      {:else if current.route === '/account/company'}
        <Companies account={buyer.account} />
      {:else}
        <Orders {base} />
      {/if}
    {/key}
  </div>
{/if}
