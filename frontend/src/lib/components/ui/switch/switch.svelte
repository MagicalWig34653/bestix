<script lang="ts">
  import { Switch } from 'bits-ui';

  // The on/off setting: the knob stretches while pressed and snaps across.
  let { checked = $bindable(false), id }: { checked?: boolean; id?: string } = $props();
</script>

<!-- The pseudo element makes the hit area large enough for a finger. -->
<Switch.Root
  {id}
  bind:checked
  data-slot="switch"
  class="group relative h-7.5 w-13 shrink-0 cursor-pointer rounded-full border-0 bg-foreground/25 p-0 transition-colors duration-200 after:absolute after:-inset-2 data-[state=checked]:bg-primary"
>
  <Switch.Thumb
    class="block size-6 translate-x-[3px] rounded-full bg-white transition-[translate,scale] duration-200 ease-[cubic-bezier(.2,1.5,.4,1)] group-active:scale-x-[1.18] data-[state=checked]:translate-x-[25px]"
  />
</Switch.Root>
