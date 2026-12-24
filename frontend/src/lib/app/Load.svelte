<script lang="ts" generics="T">
  import { untrack } from 'svelte';
  import Notice from './Notice.svelte';
  import { Button } from '$lib/components/ui/button';
  import Loading from './Loading.svelte';
  import type { Snippet } from 'svelte';
  import { ApiError } from '$lib/api';

  // Loads data for a page: placeholder, error with retry, or content. `reload` keeps the old content visible while
  // loading (`fresh` shows the placeholder instead) and drops it when loading fails: old data never looks current.
  let {
    load,
    children,
    rows = 3,
    fresh = false,
    shape,
    missing,
  }: {
    load: () => Promise<T>;
    children: Snippet<[T, () => Promise<void>]>;
    rows?: number;
    fresh?: boolean;
    /** Placeholder in the shape of the page, instead of the one for lists. */
    shape?: Snippet;
    /** Shown when what was asked for does not exist: trying again would not help. */
    missing?: Snippet;
  } = $props();
  let data = $state<{ value: T } | null>(null);
  let error = $state('');
  let gone = $state(false);

  export async function reload() {
    error = '';
    gone = false;
    if (fresh) data = null;
    try {
      data = { value: await load() };
    } catch (e) {
      data = null;
      error = (e as Error).message;
      gone = e instanceof ApiError && e.status === 404;
    }
  }
  untrack(reload);
</script>

{#if gone && missing}
  {@render missing()}
{:else if error}
  <Notice kind="error" title="Das ließ sich nicht laden" class="mb-4">
    <p class="m-0">{error}</p>
    <Button variant="outline" class="mt-2 min-h-11" onclick={reload}>Erneut versuchen</Button>
  </Notice>
{/if}
{#if data}
  {@render children(data.value, reload)}
{:else if !error}
  <Loading {rows} {shape} />
{/if}
