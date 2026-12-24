<script lang="ts">
  import { fieldCheck } from '$lib/motion';
  import { Input } from '$lib/components/ui/input';
  import { Label } from '$lib/components/ui/label';

  let {
    id,
    label,
    value = $bindable(''),
    error = '',
    type = 'text',
    autocomplete,
  }: {
    id: string;
    label: string;
    value?: string;
    error?: string;
    type?: 'text' | 'email';
    autocomplete?: import('svelte/elements').HTMLInputAttributes['autocomplete'];
  } = $props();
</script>

<div class="flex min-w-0 flex-col gap-1.5">
  <Label for={id}>{label}</Label>
  <div class="field-check" use:fieldCheck>
    <Input {id} {type} {autocomplete} class="min-h-11" bind:value aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-error` : undefined} />
  </div>
  {#if error}<p id="{id}-error" class="m-0 text-sm text-destructive">{error}</p>{/if}
</div>
