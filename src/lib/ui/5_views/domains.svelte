<script lang="ts">
	import { onMount } from 'svelte';
	import { listen } from '@tauri-apps/api/event';
	import { Plus } from 'lucide-svelte';
	import Button from '@components/controls/Button.svelte';
	import DomainForm from '@sections/DomainForm.svelte';
	import NoteHolding from '@sections/NoteHolding.svelte';
	import { catalog, library, newDomain, saveDomain, decide, preview, scoreLabel,
		type Catalog, type Library, type Domain, type Decision, type Review, type Evidence } from '@services/domains';

	let { initialId = null, initialView = null }: { initialId?: string | null; initialView?: string | null } = $props();
	let data = $state<Catalog>({ domains: [], decisions: [] });
	let collection = $state<Library>();
	let draft = $state<Domain>();
	let mode = $state<'domain' | 'holding' | 'trash'>('domain');
	let tab = $state<'review' | 'build'>('review');
	let error = $state('');
	let previewError = $state('');
	let loading = $state(true);
	let busy = $state(false);
	let reviewing = $state(false);
	let review = $state<Review>();
	let revision = $state(0);
	const sections = ['Linked notes', 'Suggestions', 'Evidence'] as const;
	let section = $state<typeof sections[number]>('Linked notes');
	let visible = $state(25);
	let filter = $state('');
	let noteChoice = $state('');
	let evidenceConcept = $state('');
	let notice = $state('');
	const saved = $derived(data.domains.find(d => d.id === draft?.id));
	const changed = $derived(draft && JSON.stringify(draft) !== JSON.stringify(saved));
	const notes = $derived((collection?.notes ?? []).filter(n => n.trashedAt === null));
	const titles = $derived(new Map(notes.map(n => [n.id, n.title || 'Untitled note'])));
	const decisions = $derived(data.decisions.filter(d => d.domainId === draft?.id));
	const linked = $derived(new Set(decisions.filter(d => d.decision === 'linked').map(d => d.noteId)));
	const choices = $derived(notes.filter(n => !linked.has(n.id) && n.title.toLowerCase().includes(filter.toLowerCase())));
	const selectedConcept = $derived(draft?.concepts.find(c => c.id === evidenceConcept) ?? draft?.concepts[0]);
	const passages = $derived(review?.evidence.filter(e => e.conceptId === selectedConcept?.id) ?? []);
	async function refresh() {
		[data, collection] = await Promise.all([catalog(), library()]);
		revision++;
	}
	function open(domain: Domain, editing = false) {
		mode = 'domain'; draft = structuredClone($state.snapshot(domain)); tab = editing ? 'build' : 'review';
		section = 'Linked notes'; visible = 25; evidenceConcept = ''; noteChoice = ''; filter = ''; notice = ''; error = '';
	}
	async function load() {
		loading = true; error = '';
		try {
			await refresh();
			const view = initialView;
			if (view === 'holding' || view === 'trash') mode = view;
			else {
				const first = data.domains.find(d => d.id === initialId) ?? data.domains[0];
				if (first) open(first); else open(newDomain(), true);
			}
		} catch (e) { error = String(e); } finally { loading = false; }
	}
	onMount(() => {
		void load();
		let timer: ReturnType<typeof setTimeout>;
		let active = true;
		function changed() {
			clearTimeout(timer);
			if (active) timer = setTimeout(() => { void refresh().catch(e => error = String(e)); }, 150);
		}
		const subscriptions = ['note://item-added', 'note://item-updated', 'note://import-status'].map(event => listen(event, changed));
		return () => { active = false; clearTimeout(timer); for (const sub of subscriptions) void sub.then(stop => stop()); };
	});
	$effect(() => {
		void revision;
		const domain = draft && mode === 'domain' ? $state.snapshot(draft) : null;
		let current = true;
		review = undefined; previewError = ''; reviewing = Boolean(domain);
		const timer = setTimeout(async () => {
			if (!domain) return;
			try { const result = await preview(domain); if (current) review = result; }
			catch (e) { if (current) previewError = String(e); }
			finally { if (current) reviewing = false; }
		}, 180);
		return () => { current = false; clearTimeout(timer); };
	});
	async function mutate(action: () => Promise<void>) {
		busy = true; error = ''; notice = '';
		try { await action(); await refresh(); return true; }
		catch (e) { error = String(e); return false; } finally { busy = false; }
	}
	async function save() {
		if (!draft) return;
		const domain = $state.snapshot(draft);
		domain.name = domain.name.trim();
		domain.keywords = [...new Set(domain.keywords.map(k => k.trim()).filter(Boolean))];
		if (await mutate(() => saveDomain(domain))) { open(domain); notice = 'Domain saved'; }
	}
	async function assign(noteId: string, decision: Decision | null) {
		if (!saved || !noteId) return;
		if (await mutate(() => decide(saved!.id, noteId, decision))) noteChoice = '';
	}
	function stamp(ms: number) {
		const seconds = Math.floor(ms / 1000);
		return Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
	}
</script>
{#snippet noteLink(id: string)}
	<a class="sf-label-md text-fg hover:underline" href={'/notes/' + encodeURIComponent(id)}>{titles.get(id) ?? 'Untitled note'}</a>
{/snippet}
{#snippet passage(hit: Evidence)}
	<blockquote class="border-l-2 border-rim pl-3 sf-body-md text-fg">{hit.text}</blockquote>
	<p class="sf-meta-sm text-fg-dim">{[hit.speaker, hit.startMs !== null ? stamp(hit.startMs) : null, scoreLabel(hit.score) + ' similarity'].filter(Boolean).join(' · ')}</p>
	{#if hit.before || hit.after}<details class="sf-meta-sm text-fg-dim">
		<summary class="cursor-pointer">Nearby lines</summary>
		{#if hit.before}<p class="mt-1">Before · {hit.before}</p>{/if}
		{#if hit.after}<p class="mt-1">After · {hit.after}</p>{/if}
	</details>{/if}
{/snippet}

<section class="flex h-full min-h-0 flex-col">
	<header class="flex items-center justify-between border-b border-card px-6 py-4">
		<h1 class="sf-headline-sm">Domains</h1>
		<Button size="small" icon={Plus} disabled={busy} onclick={() => open(newDomain(), true)}>New domain</Button>
	</header>
	<div class="flex min-h-0 flex-1 flex-wrap overflow-auto">
		<nav aria-label="Domains" class="min-w-36 space-y-1 border-r border-card bg-panel p-3">
			{#each data.domains as domain (domain.id)}
				<button class="sf-label-md block w-full rounded-md px-3 py-2 text-left hover:bg-fill" class:bg-card={mode === 'domain' && draft?.id === domain.id} disabled={busy} onclick={() => open(domain)}>{domain.name}</button>
			{/each}
			<div class="mt-3 border-t border-card pt-2">
				<button class="sf-label-md block w-full rounded-md px-3 py-2 text-left hover:bg-fill" class:bg-card={mode === 'holding'} onclick={() => mode = 'holding'}>Unlinked notes</button>
				<button class="sf-label-md block w-full rounded-md px-3 py-2 text-left hover:bg-fill" class:bg-card={mode === 'trash'} onclick={() => mode = 'trash'}>Trash</button>
			</div>
		</nav>
		<div class="min-w-0 flex-1 basis-64 overflow-auto p-5">
		<div class="mx-auto max-w-3xl space-y-4">
			{#if error}<p role="alert" class="sf-body-md text-destructive">{error}</p>{#if !collection}<Button size="small" onclick={load}>Retry</Button>{/if}{/if}
			{#if loading}<p class="sf-body-md text-fg-dim">Loading…</p>
			{:else if mode !== 'domain' && collection}
				{#key mode}<NoteHolding data={collection} trash={mode === 'trash'} {refresh}/>{/key}
			{:else if draft}
				<div class="flex flex-wrap items-center justify-between gap-2">
					<h2 class="sf-headline-sm">{draft.name || 'New domain'}</h2>
					<div class="flex gap-1">
						<Button size="small" variant={tab === 'build' ? 'active' : 'normal'} onclick={() => tab = 'build'}>Build</Button>
						<Button size="small" variant={tab === 'review' ? 'active' : 'normal'} disabled={!saved} onclick={() => tab = 'review'}>Review</Button>
						<Button size="small" variant="primary" disabled={busy || !changed || !draft.name.trim()} onclick={save}>Save domain</Button>
					</div>
				</div>
				{#if notice}<p role="status" class="sf-meta-sm text-fg-dim">{notice}</p>{/if}
				{#if tab === 'build'}<DomainForm bind:domain={draft}/>
				{:else if draft.description}<p class="sf-body-md text-fg-dim">{draft.description}</p>{/if}
				{#if draft.concepts.length}
					<label class="sf-label-md flex items-center gap-3">Minimum similarity
						<input class="min-w-12 flex-1" type="range" min="0" max="1" step="0.01" bind:value={draft.threshold} />
						<output>{scoreLabel(draft.threshold)}</output>
					</label>
				{/if}
				{#if previewError}<p role="alert" class="sf-body-md text-destructive">{previewError}</p>{/if}
				{#if reviewing}<p role="status" class="sf-meta-sm text-fg-dim">Finding matches…</p>{/if}
				{#if tab === 'review' && saved}
					<nav aria-label="Review sections" class="flex flex-wrap gap-2 border-b border-card pb-2">
						{#each sections as name}
							<Button size="small" variant={section === name ? 'active' : 'ghost'} onclick={() => { section = name; visible = 25; }}>{name}</Button>
						{/each}
					</nav>
				{/if}
				{#if review && (tab === 'build' || section === 'Suggestions')}
					<h3 class="sf-section-label">Suggested notes · {review.suggestions.length}</h3>
					{#each review.suggestions.slice(0, visible) as match (match.noteId)}
						<div class="space-y-2 rounded-md border border-card p-3">
							{@render noteLink(match.noteId)}
							{#if match.passage}{@render passage(match.passage)}{/if}
							{#if match.keywords.length}<p class="sf-meta-sm text-fg-dim">{match.keywords.join(' · ')}</p>{/if}
							{#if saved}<div class="flex gap-2">
								<Button size="small" disabled={busy} onclick={() => assign(match.noteId, 'linked')}>Link note</Button>
								<Button size="small" variant="ghost" disabled={busy} onclick={() => assign(match.noteId, 'rejected')}>Reject</Button>
							</div>{/if}
						</div>
					{:else}<p class="sf-body-md text-fg-dim">No suggested notes.</p>{/each}
					{#if review.suggestions.length > visible}<Button size="small" onclick={() => visible += 25}>Show more notes</Button>{/if}
				{/if}
				{#if review && (tab === 'build' || section === 'Evidence')}
					{#if review.overlap.length}
						<details class="space-y-2"><summary class="sf-label-md cursor-pointer">Concept overlap</summary>
							{#each review.overlap as pair}
								<p class="sf-body-md">{draft.concepts.find(c => c.id === pair.left)?.text} ↔ {draft.concepts.find(c => c.id === pair.right)?.text}</p>
								<p class="sf-meta-sm text-fg-dim">{scoreLabel(pair.similarity)} similarity · {pair.shared} shared passages</p>
							{/each}
						</details>
					{/if}
				{/if}
				{#if saved && tab === 'review'}
					{#if section === 'Evidence' && selectedConcept}
						<label class="sf-section-label block">Concept evidence
							<select class="sf-input mt-2 block w-full p-2" value={selectedConcept.id} onchange={e => { evidenceConcept = e.currentTarget.value; visible = 25; }}>
								{#each draft.concepts as concept}<option value={concept.id}>{concept.text}</option>{/each}
							</select>
						</label>
						{#if review}{#each passages.slice(0, visible) as hit (hit.chunkId)}
							<div class="space-y-2 rounded-md border border-card p-3">{@render noteLink(hit.noteId)}{@render passage(hit)}</div>
						{:else}<p class="sf-body-md text-fg-dim">No matching passages in linked notes.</p>{/each}{/if}
						{#if passages.length > visible}<Button size="small" onclick={() => visible += 25}>Show more passages</Button>{/if}
					{:else if section === 'Evidence'}<p class="sf-body-md text-fg-dim">Add a concept in Build to find passages.</p>{/if}
					{#if section === 'Linked notes'}
					<h3 class="sf-section-label">Linked notes · {linked.size}</h3>
					{#each [...linked] as id (id)}
						<div class="flex items-center justify-between gap-2">{@render noteLink(id)}<Button size="small" disabled={busy} onclick={() => assign(id, null)}>Unlink</Button></div>
					{/each}
					<fieldset class="space-y-2 rounded-md border border-card p-3"><legend class="sf-label-md px-1">Link a note</legend>
						<input class="sf-input w-full p-2" aria-label="Find a note" placeholder="Find a note by title" bind:value={filter}/>
						<div class="flex items-center gap-2"><select aria-label="Note to link" class="sf-input min-w-0 flex-1 p-2" bind:value={noteChoice}>
							<option value="">Choose note…</option>{#each choices as n}<option value={n.id}>{n.title || 'Untitled note'}</option>{/each}
						</select><Button size="small" disabled={!noteChoice || busy} onclick={() => assign(noteChoice, 'linked')}>Link note</Button></div>
					</fieldset>
					{/if}
					{#if section === 'Suggestions' && decisions.some(d => d.decision === 'rejected')}
						<details><summary class="sf-label-md cursor-pointer">Rejected notes</summary>
							{#each decisions.filter(d => d.decision === 'rejected') as rejected}
								<div class="flex items-center justify-between py-1">{@render noteLink(rejected.noteId)}<Button size="small" disabled={busy} onclick={() => assign(rejected.noteId, null)}>Undo rejection</Button></div>
							{/each}
						</details>
					{/if}
				{/if}
			{/if}
		</div>
		</div>
	</div>
</section>
