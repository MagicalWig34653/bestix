<script lang="ts">
  import Notice from './Notice.svelte';
  import * as Dialog from '$lib/components/ui/dialog';
  import { Button } from '$lib/components/ui/button';
  import type { Snippet } from 'svelte';

  // A dialog with one action. The dialog stays open and shows the reason when the action fails.
  let {
    open = $bindable(false),
    title,
    description = '',
    action,
    destructive = false,
    onsubmit,
    onCloseAutoFocus,
    answer = true,
    children,
  }: {
    open?: boolean;
    title: string;
    description?: string;
    action: string;
    destructive?: boolean;
    onsubmit: () => Promise<void>;
    /** Where the focus goes when the dialog is gone; by default back to what opened it. */
    onCloseAutoFocus?: (e: Event) => void;
    /** false: after a failure the button keeps its name; the shop says what is wrong in words only. */
    answer?: boolean;
    children?: Snippet;
  } = $props();
  let error = $state('');
  let busy = $state(false);
  $effect(() => {
    if (open) error = '';
  });

  async function submit(event: Event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    error = '';
    try {
      await onsubmit();
      open = false;
    } catch (e) {
      error = (e as Error).message;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog.Root bind:open>
  <Dialog.Content class="max-h-[90dvh] overflow-y-auto sm:max-w-md" {onCloseAutoFocus}>
    <Dialog.Header>
      <Dialog.Title>{title}</Dialog.Title>
      {#if description}<Dialog.Description>{description}</Dialog.Description>{/if}
    </Dialog.Header>
    <form class="flex flex-col gap-4" onsubmit={submit} novalidate>
      {@render children?.()}
      {#if error}
        <Notice kind="error">{error}</Notice>
      {/if}
      <Dialog.Footer>
        <Button type="button" variant="outline" class="min-h-11" onclick={() => (open = false)}>Abbrechen</Button>
        <Button type="submit" variant={destructive ? 'destructive' : 'default'} class="min-h-11" disabled={busy} {busy} failed={answer && !!error}>{action}</Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
