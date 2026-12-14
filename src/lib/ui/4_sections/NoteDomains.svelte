<script lang="ts">
	import { onMount } from 'svelte';
	import Button from '@components/controls/Button.svelte';
	import { catalog, library, decide, keepNotes, type Catalog, type Lifecycle } from '@services/domains';
	let { id }: { id: string } = $props();
	let data = $state<Catalog>();
	let note = $state<Lifecycle>();
	let error = $state('');
	let busy = $state(false);
	async function refresh() {
		const [domains, all] = await Promise.all([catalog(), library()]);
		data = domains;
		note = all.notes.find(n => n.id === id);
	}
	async function run(action?: () => Promise<void>) {
		error = ''; busy = true;
		try { await action?.(); await refresh(); } catch (e) { error = String(e); } finally { busy = false; }
	}
	onMount(() => { void run(); });
</script>
<section class="space-y-3">
	<h2 class="sf-section-label">Domains</h2>
	{#if error}<p role="alert" class="sf-body-md text-destructive">{error}</p>{/if}
	{#if note}
		<label class="sf-label-md flex items-center gap-2">
			<input type="checkbox" checked={note.manualKeep} disabled={busy} onchange={(e) => { const checked = e.currentTarget.checked; void run(() => keepNotes([id], checked)); }}/> Always keep this note
		</label>
		{#if note.linked && !note.manualKeep}<p class="sf-meta-sm text-fg-dim">Kept by a domain link</p>{/if}
	{/if}
	{#each data?.domains ?? [] as domain (domain.id)}
		{@const linked = data?.decisions.some(d => d.domainId === domain.id && d.noteId === id && d.decision === 'linked')}
		<div class="flex items-center justify-between gap-2 border-b border-card py-2">
			<a class="sf-label-md text-fg hover:underline" href={'/domains?id=' + encodeURIComponent(domain.id)}>{domain.name}</a>
			<Button size="small" disabled={busy} onclick={() => run(() => decide(domain.id, id, linked ? null : 'linked'))}>{linked ? 'Unlink' : 'Link'}</Button>
		</div>
	{:else}{#if data}<p class="sf-body-md text-fg-dim">No domains yet.</p>{/if}{/each}
	<a class="sf-label-md text-fg-dim hover:text-fg" href="/domains">Manage domains →</a>
</section>
