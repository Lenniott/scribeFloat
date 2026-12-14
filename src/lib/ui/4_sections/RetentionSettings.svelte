<script lang="ts">
	import { onMount } from 'svelte';
	import { library, setPolicy, type Policy } from '@services/domains';
	import Button from '@components/controls/Button.svelte';
	import SettingsSection from '@primitives/form/SettingsSection.svelte';
	let policy=$state<Policy>(); let count=$state(0); let message=$state(''); let busy=$state(false);
	onMount(()=>{void library().then(data=>{policy=data.policy; count=data.notes.filter(n=>!n.trashedAt&&!n.linked&&!n.manualKeep).length;}).catch(e=>message=String(e));});
	async function save(){if(!policy)return;busy=true;try{await setPolicy(policy);message='Saved';}catch(e){message=String(e);}finally{busy=false;}}
</script>
<SettingsSection title="Note retention">
	{#if policy}<div class="space-y-3 sf-label-md">
		<label class="block"><input type="checkbox" bind:checked={policy.enabled}/> Move unkept notes to Trash automatically</label>
		<a class="block text-fg-dim hover:underline" href="/domains?view=holding">Review {count} unkept notes →</a>
		<label class="flex items-center justify-between">Days before Trash<input class="sf-input w-20 p-1.5" type="number" min="1" bind:value={policy.holdingDays}/></label>
		<label class="flex items-center justify-between">Days in Trash<input class="sf-input w-20 p-1.5" type="number" min="1" bind:value={policy.trashDays}/></label>
		<Button size="small" disabled={busy || !(policy.holdingDays>0 && policy.trashDays>0)} onclick={save}>Save retention</Button>
	</div>{/if}
	{#if message}<p class="sf-meta-sm" role="status">{message}</p>{/if}
</SettingsSection>
