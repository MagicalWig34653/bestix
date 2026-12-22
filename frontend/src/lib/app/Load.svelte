<script lang="ts" generics="T">
  import { untrack } from 'svelte';
  import * as Alert from '$lib/components/ui/alert';
  import { Button } from '$lib/components/ui/button';
  import Loading from './Loading.svelte';
  import type { Snippet } from 'svelte';

  // Loads data for a page: placeholder, error with retry, or content. `reload` keeps the old content visible while
  // loading (`fresh` shows the placeholder instead) and drops it when loading fails: old data never looks current.
  let {
    load,
    children,
    rows = 3,
    fresh = false,
  }: { load: () => Promise<T>; children: Snippet<[T, () => Promise<void>]>; rows?: number; fresh?: boolean } = $props();
  let data = $state<{ value: T } | null>(null);
  let error = $state('');

  export async function reload() {
    error = '';
    if (fresh) data = null;
    try {
      data = { value: await load() };
    } catch (e) {
      data = null;
      error = (e as Error).message;
    }
  }
  untrack(reload);
</script>

{#if error}
  <Alert.Root variant="destructive" class="mb-4">
    <Alert.Title>Das ließ sich nicht laden</Alert.Title>
    <Alert.Description>
      <p>{error}</p>
      <Button variant="outline" class="mt-2 min-h-11" onclick={reload}>Erneut versuchen</Button>
    </Alert.Description>
  </Alert.Root>
{/if}
{#if data}
  {@render children(data.value, reload)}
{:else if !error}
  <Loading {rows} />
{/if}
