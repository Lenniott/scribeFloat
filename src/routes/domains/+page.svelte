<script lang="ts">
	import { page } from '$app/state';
	import Domains from '@views/domains.svelte';
</script>
<Domains initialId={page.url.searchParams.get('id')} initialView={page.url.searchParams.get('view')}/>
