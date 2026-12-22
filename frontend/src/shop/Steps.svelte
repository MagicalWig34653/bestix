<script lang="ts">
  let { step }: { step: 1 | 2 | 3 } = $props();
  const names = ['Karten', 'Ihre Angaben', 'Fertig'];
</script>

<ol class="m-0 mb-4 flex list-none gap-2 p-0 text-sm font-semibold" aria-label="Schritte der Bestellung">
  {#each names as name, i (name)}
    <li class="flex-1 border-t-4 pt-1 {i < step ? 'border-primary' : 'border-border text-muted-foreground'}" aria-current={i + 1 === step ? 'step' : undefined}>
      {name}
    </li>
  {/each}
</ol>
