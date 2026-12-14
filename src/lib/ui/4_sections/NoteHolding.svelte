<script lang="ts">
	import Button from '@components/controls/Button.svelte';
	import { keepNotes, restore, type Library } from '@services/domains';
	let { data, trash, refresh }: { data: Library; trash: boolean; refresh: () => Promise<void> } = $props();
	let notes = $derived(data.notes.filter(n => trash ? n.trashedAt !== null : n.trashedAt === null && !n.manualKeep && !n.linked));
	let selected = $state<string[]>([]);
	let error = $state('');
	let busy = $state(false);
	async function act(action: () => Promise<void>) {
		busy = true; error = '';
		try { await action(); selected = []; await refresh(); } catch (e) { error = String(e); } finally { busy = false; }
	}
</script>
<div class="space-y-3">
	<h2 class="sf-headline-sm">{trash ? 'Trash' : 'Unlinked notes'} <span class="text-fg-muted">{notes.length}</span></h2>
	{#if trash}<p class="sf-body-md text-fg-dim">Deleted after {data.policy.trashDays} days in Trash.</p>
	{:else}
		<p class="sf-body-md text-fg-dim">{data.policy.enabled ? 'Moved to Trash after ' + data.policy.holdingDays + ' days.' : 'Automatic expiry is off.'}</p>
		{#if notes.length}<div class="flex items-center gap-3">
			<label class="sf-label-md"><input type="checkbox" checked={selected.length === notes.length} onchange={e => selected = e.currentTarget.checked ? notes.map(n => n.id) : []}/> Select all</label>
			<Button size="small" disabled={busy || !selected.length} onclick={() => act(() => keepNotes(selected, true))}>Keep selected</Button>
		</div>{/if}
	{/if}
	{#if error}<p role="alert" class="text-destructive">{error}</p>{/if}
	{#each notes as note (note.id)}
		<div class="flex items-center gap-2 border-b border-card py-2">
			{#if trash}<span class="sf-body-md flex-1">{note.title || 'Untitled note'}</span><Button size="small" disabled={busy} onclick={() => act(() => restore(note.id))}>Restore</Button>
			{:else}<input aria-label={'Select ' + note.title} type="checkbox" value={note.id} bind:group={selected}/><a class="sf-body-md hover:underline" href={'/notes/' + encodeURIComponent(note.id)}>{note.title || 'Untitled note'}</a>{/if}
		</div>
	{:else}<p class="sf-body-md text-fg-dim">{trash ? 'Trash is empty.' : 'No unkept notes.'}</p>{/each}
</div>
