<script lang="ts">
  import { ChevronRight } from '@lucide/svelte';
  import * as Card from '$lib/components/ui/card';
  import { formatPrice, formatStart } from '$lib/api';
  import { pageHeading, type Front } from '$lib/shop/shop.svelte';

  let { front, base }: { front: Front; base: string } = $props();
</script>

<h1 class="mt-2 mb-4 text-3xl font-bold tracking-tight outline-none" use:pageHeading={`Veranstaltungen – ${front.organizer.name}`}>Veranstaltungen</h1>
{#if front.events.length === 0}
  <Card.Root>
    <Card.Content>
      <h2 class="m-0 text-lg font-semibold">Zurzeit gibt es keine Karten</h2>
      <p class="m-0 text-muted-foreground">Sobald der Verkauf für eine Veranstaltung beginnt, finden Sie sie hier.</p>
    </Card.Content>
  </Card.Root>
{:else}
  <ul class="m-0 flex list-none flex-col gap-3 p-0">
    {#each front.events as event (event.id)}
      <li>
        <a href="#{base}/event/{event.id}" class="block text-foreground no-underline">
          <Card.Root>
            <Card.Content class="flex items-center gap-3">
              <div class="min-w-0 flex-1">
                <h2 class="m-0 text-lg font-semibold break-words">{event.name}</h2>
                <p class="m-0 text-sm text-muted-foreground">{formatStart(event.starts_at)} · {event.location}</p>
                <p class="m-0 text-sm font-medium">
                  {#if event.sold_out}
                    Ausverkauft
                  {:else if event.from_cents !== null}
                    {event.from_cents === 0 ? 'Kostenlos' : `ab ${formatPrice(event.from_cents)}`}
                  {/if}
                </p>
              </div>
              <ChevronRight class="shrink-0 text-muted-foreground" aria-hidden="true" />
            </Card.Content>
          </Card.Root>
        </a>
      </li>
    {/each}
  </ul>
{/if}
