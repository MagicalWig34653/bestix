<script lang="ts">
  import { fieldCheck } from '$lib/motion';
  import { Input } from '$lib/components/ui/input';
  import { Label } from '$lib/components/ui/label';
  import type { HTMLInputAttributes } from 'svelte/elements';

  let {
    label,
    value = $bindable(''),
    help = '',
    id,
    ...rest
  }: { label: string; value?: string; help?: string; id: string } & Omit<HTMLInputAttributes, 'value' | 'files' | 'type'> & {
      type?: 'text' | 'email' | 'password' | 'datetime-local';
    } = $props();
</script>

<div class="flex flex-col gap-1.5">
  <Label for={id}>{label}</Label>
  <div class="field-check" use:fieldCheck>
    <Input {id} class="min-h-11" bind:value aria-describedby={help ? `${id}-help` : undefined} {...rest} />
  </div>
  {#if help}<p id="{id}-help" class="m-0 text-sm text-muted-foreground">{help}</p>{/if}
</div>
