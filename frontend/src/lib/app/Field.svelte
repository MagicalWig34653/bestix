<script lang="ts">
  import { CircleX } from '@lucide/svelte';
  import { fieldCheck } from '$lib/motion';
  import { Input } from '$lib/components/ui/input';
  import { Label } from '$lib/components/ui/label';
  import type { HTMLInputAttributes } from 'svelte/elements';

  let {
    label,
    value = $bindable(''),
    help = '',
    error = '',
    id,
    ...rest
  }: { label: string; value?: string; help?: string; error?: string; id: string } & Omit<HTMLInputAttributes, 'value' | 'files' | 'type'> & {
      type?: 'text' | 'email' | 'password' | 'date' | 'datetime-local';
    } = $props();
</script>

<div class="flex flex-col gap-1.5">
  <Label for={id}>{label}</Label>
  <div class="field-check" use:fieldCheck>
    <Input
      {id}
      class="min-h-11"
      bind:value
      aria-invalid={error ? true : undefined}
      aria-describedby={[error && `${id}-error`, help && `${id}-help`].filter(Boolean).join(' ') || undefined}
      {...rest}
    />
  </div>
  {#if error}
    <p id="{id}-error" class="m-0 flex items-start gap-1.5 text-sm text-destructive">
      <CircleX class="mt-0.5 shrink-0" size={16} aria-hidden="true" />{error}
    </p>
  {/if}
  {#if help}<p id="{id}-help" class="m-0 text-sm text-muted-foreground">{help}</p>{/if}
</div>
