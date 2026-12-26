<script lang="ts">
  import FormDialog from './FormDialog.svelte';
  import { app } from './state.svelte';

  // Input that leaving the page would throw away: every way out asks first.
  let { dirty }: { dirty: () => boolean } = $props();

  $effect(() => {
    app.unsaved = dirty;
    return () => (app.unsaved = app.pending = null);
  });
  function discard() {
    const go = app.pending;
    app.unsaved = app.pending = null;
    go?.();
    return Promise.resolve();
  }
</script>

<svelte:window onbeforeunload={(e) => app.unsaved?.() && e.preventDefault()} />

<FormDialog
  bind:open={() => app.pending !== null, (open) => !open && (app.pending = null)}
  title="Eingaben verwerfen?"
  description="Sie sind noch nicht gespeichert."
  action="Verwerfen"
  destructive
  onsubmit={discard}
/>
