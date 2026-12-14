<script lang="ts">
	import { onMount } from 'svelte';
	import Button from '@components/controls/Button.svelte';
	import SettingsSection from '@primitives/form/SettingsSection.svelte';
	import { DEFAULT_TRANSCRIPT_CLEANER_PROMPT } from '$lib/prompts';
	import { loadCleanerPrompt, saveCleanerPrompt } from '@services/transcriptCleaner';

	let saved = $state<string | null>(null);
	let draft = $state('');
	let busy = $state(false);
	let error = $state('');
	let status = $state('');

	async function load() {
		busy = true;
		error = '';
		try {
			saved = await loadCleanerPrompt();
			draft = saved;
		} catch {
			error = 'Could not load the cleaner prompt.';
		} finally {
			busy = false;
		}
	}

	async function save(prompt: string | null) {
		busy = true;
		error = '';
		status = '';
		try {
			await saveCleanerPrompt(prompt);
			saved = prompt?.trim() || DEFAULT_TRANSCRIPT_CLEANER_PROMPT;
			draft = saved;
			status = 'Cleaner prompt saved.';
		} catch {
			error = 'Could not save the cleaner prompt.';
		} finally {
			busy = false;
		}
	}

	onMount(() => { void load(); });
</script>

<SettingsSection title="Transcript cleaner prompt" description="Included when you choose Copy with prompt in a note.">
	{#if saved !== null}
		<textarea
			aria-label="Transcript cleaner prompt"
			class="sf-input w-full resize-y p-3"
			rows="8"
			bind:value={draft}
			oninput={() => { status = ''; }}
			disabled={busy}
		></textarea>
		<div class="flex flex-wrap items-center gap-2">
			<Button size="small" disabled={busy || !draft.trim() || draft.trim() === saved} onclick={() => save(draft)}>Save prompt</Button>
			<Button size="small" variant="ghost" disabled={busy || (saved === DEFAULT_TRANSCRIPT_CLEANER_PROMPT && draft === saved)} onclick={() => save(null)}>Restore default</Button>
		</div>
	{:else if busy}
		<p class="sf-body-sm text-fg-dim">Loading prompt…</p>
	{:else if error}
		<Button size="small" onclick={load}>Retry</Button>
	{/if}
	{#if error}<p role="alert" class="sf-body-sm text-destructive">{error}</p>{/if}
	{#if status}<p role="status" class="sf-body-sm text-fg-dim">{status}</p>{/if}
</SettingsSection>
