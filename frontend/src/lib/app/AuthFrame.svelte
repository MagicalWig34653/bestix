<script lang="ts">
  import * as Card from '$lib/components/ui/card';
  import type { Snippet } from 'svelte';
  import { app } from './state.svelte';

  let { title, children }: { title: string; children: Snippet } = $props();
</script>

<main class="flex min-h-dvh items-center justify-center p-4">
  <div class="w-full max-w-sm">
    <p class="m-0 mb-4 flex items-center justify-center gap-2 text-lg font-semibold">
      <img src="/icon.svg" alt="" width="28" height="28" />{app.name}
    </p>
    <Card.Root>
      <Card.Content>
        <h1 class="m-0 mb-4 text-xl font-semibold">{title}</h1>
        {@render children()}
      </Card.Content>
    </Card.Root>
  </div>
</main>
