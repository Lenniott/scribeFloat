<script lang="ts">
	import ScrollablePanel from '@primitives/layout/ScrollBody.svelte';
	import AnimatedEllipsis from '@primitives/display/AnimatedEllipsis.svelte';

	type Segment = { start_ms: number; end_ms: number; text: string };

	let {
		segments,
		transcribing,
	}: {
		segments: Segment[];
		transcribing: boolean;
	} = $props();

	const body = $derived(segments.map((s) => s.text).join('\n').trim());
	const statusLabel = $derived(transcribing ? 'Transcribing' : 'Listening');
</script>

<div class="flex min-h-0 flex-1 flex-col">
	<ScrollablePanel class="py-3">
		{#if body}
			<p class="sf-body-md wrap-break-word whitespace-pre-wrap text-fg">{body}</p>
			<p class="sf-meta-sm mt-3 text-fg-dim">{statusLabel}<AnimatedEllipsis /></p>
		{:else}
			<p class="sf-body-md text-fg-dim">{statusLabel}<AnimatedEllipsis /></p>
		{/if}
	</ScrollablePanel>
	<p class="sf-meta-sm shrink-0 border-t border-card px-4 py-2 text-fg-muted">
		Live preview — final transcript confirms after save
	</p>
</div>