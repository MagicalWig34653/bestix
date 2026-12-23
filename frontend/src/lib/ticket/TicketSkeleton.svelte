<script lang="ts">
  import { Skeleton } from '$lib/components/ui/skeleton';
  import Ticket from './Ticket.svelte';

  // Loading placeholder with the outline of the ticket that will lie here.
  let { hero = false }: { hero?: boolean } = $props();
</script>

<Ticket paper="none" class={hero ? 'hero' : ''}>
  {#snippet main()}
    <div class="flex flex-col gap-2 {hero ? 'min-h-52' : 'min-h-16'}">
      <Skeleton class="{hero ? 'h-10' : 'h-6'} w-3/4 motion-reduce:animate-none" />
      <Skeleton class="h-4 w-1/2 motion-reduce:animate-none" />
      <Skeleton class="h-4 w-1/3 motion-reduce:animate-none" />
    </div>
  {/snippet}
  {#snippet stub()}<Skeleton class="size-12 motion-reduce:animate-none" />{/snippet}
</Ticket>
