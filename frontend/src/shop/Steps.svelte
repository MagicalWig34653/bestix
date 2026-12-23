<script lang="ts">
  import type { Shape } from '$lib/ticket/design';
  import Punch from '$lib/ticket/Punch.svelte';

  let { step, punch }: { step: 1 | 2 | 3; punch: Shape } = $props();
  const names = ['Karten', 'Ihre Angaben', 'Fertig'];
</script>

<!-- Finished steps are holed. -->
<ol class="m-0 mb-4 flex list-none flex-wrap gap-x-5 gap-y-2 p-0 text-sm" aria-label="Schritte der Bestellung">
  {#each names as name, i (name)}
    <li class="flex items-center gap-2 {i + 1 === step ? 'font-bold' : 'text-muted-foreground'}" aria-current={i + 1 === step ? 'step' : undefined}>
      <Punch shape={punch} on={i + 1 < step || step === 3} class="pu-step" />{name}
    </li>
  {/each}
</ol>
