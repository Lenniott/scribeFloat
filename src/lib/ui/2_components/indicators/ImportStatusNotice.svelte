<script lang="ts">
	import ProgressBar from '@primitives/display/ProgressBar.svelte';
	import Button from '../controls/Button.svelte';
	import type { ImportStatus } from '@services/historyActions';

	let {
		status,
		onretry,
		retrying = false,
	}: {
		status: ImportStatus | null;
		onretry: () => void;
		retrying?: boolean;
	} = $props();

	const percent = $derived(
		status?.state === 'running' && status.total > 0
			? Math.round((status.done / status.total) * 100)
			: 0,
	);
</script>

{#if status?.state === 'running'}
	<div class="flex flex-col gap-2 rounded-md border border-rim bg-fill px-3 py-2" role="status">
		<p class="sf-label-sm text-fg">
			Importing your existing notes… {status.done} of {status.total}
		</p>
		<ProgressBar progress={percent} fluid statusLabel="Importing notes" />
	</div>
{:else if status?.state === 'failed'}
	<div
		class="flex items-start justify-between gap-3 rounded-md border border-destructive/40 bg-fill px-3 py-2"
		role="alert"
	>
		<div class="min-w-0">
			<p class="sf-label-sm text-destructive">Couldn't import your existing notes.</p>
			<p class="sf-label-sm break-words text-fg-dim">{status.error}</p>
			<p class="sf-label-sm text-fg-muted">
				Notes already imported are safe. ScribeFloat will also try again next launch.
			</p>
		</div>
		<Button size="small" variant="normal" disabled={retrying} onclick={onretry}>Retry</Button>
	</div>
{/if}
