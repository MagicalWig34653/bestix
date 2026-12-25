<script lang="ts">
  import Page from '$lib/app/Page.svelte';
  import { app } from '$lib/app/state.svelte';
  import MailEditor from './MailEditor.svelte';
</script>

<Page title="Mails" intro="Was Ihre Käufer per Mail bekommen. Betreff und Text bestimmen Sie.">
  {#key app.organizer?.id}
    <MailEditor organizer={app.organizer!.id} />
  {/key}
</Page>
