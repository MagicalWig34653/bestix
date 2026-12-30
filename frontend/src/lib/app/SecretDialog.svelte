<script lang="ts">
  import * as Dialog from '$lib/components/ui/dialog';
  import { Button } from '$lib/components/ui/button';

  // Shows a link or token once, with a copy button. Closing it is the end: the service cannot show it again.
  let { value = $bindable(''), title, description }: { value: string; title: string; description: string } = $props();
  let copied = $state(false);
  let field = $state<HTMLTextAreaElement | null>(null);

  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      copied = true;
    } catch {
      field?.select();
    }
  }
</script>

<Dialog.Root
  open={value !== ''}
  onOpenChange={(open) => {
    if (!open) {
      value = '';
      copied = false;
    }
  }}
>
  <Dialog.Content class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>{title}</Dialog.Title>
      <Dialog.Description>{description}</Dialog.Description>
    </Dialog.Header>
    <textarea
      bind:this={field}
      class="min-h-24 w-full rounded-md border border-input bg-background p-2 font-mono text-base break-all pointer-fine:md:text-sm"
      readonly
      aria-label={title}
      {value}
      onfocus={(e) => e.currentTarget.select()}></textarea>
    <Dialog.Footer>
      <Button variant="outline" class="min-h-11" onclick={copy}>{copied ? 'Kopiert' : 'Kopieren'}</Button>
      <Button
        class="min-h-11"
        onclick={() => {
          value = '';
          copied = false;
        }}>Fertig</Button
      >
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>
