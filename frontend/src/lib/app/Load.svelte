<script lang="ts" generics="T">
  import { untrack } from 'svelte';
  import Notice from './Notice.svelte';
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
  <Notice kind="error" title="Das ließ sich nicht laden" class="mb-4">
    <p class="m-0">{error}</p>
    <Button variant="outline" class="mt-2 min-h-11" onclick={reload}>Erneut versuchen</Button>
  </Notice>
{/if}
{#if data}
  {@render children(data.value, reload)}
{:else if !error}
  <Loading {rows} />
{/if}
