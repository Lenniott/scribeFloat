<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { invoke } from "@tauri-apps/api/core";
	import { listen } from "@tauri-apps/api/event";
	import { X as Close } from "lucide-svelte";
	import AnimatedEllipsis from "@primitives/display/AnimatedEllipsis.svelte";
	import RecordingStatusDot from "@primitives/display/StatusDot.svelte";
	import IconButton from "@components/controls/IconButton.svelte";
	import ProgressBar from "@primitives/display/ProgressBar.svelte";
	import { UPLOAD_STEPS, type ProcessingStage } from "@utils/processingFeedback";
	import { createCaptureProgress } from "@stores/captureProgress.svelte";

	type TranscribeState = "IDLE" | "TRANSCRIBING" | "DONE" | "ERROR";

	type TranscribeStateEvent = {
		state: TranscribeState;
		progress?: number;
		processing_stage?: ProcessingStage;
		total_items?: number;
		completed_items?: number;
		failed_items?: number;
		error?: string;
	};

	let hudState = $state<TranscribeState>("TRANSCRIBING");
	let errorText = $state("");
	let progress = 0;
	let processingStage: ProcessingStage = "LOADING_MODEL";
	let completed = $state(0);
	let total = $state(0);
	let failed = $state(0);

	const capture = createCaptureProgress(UPLOAD_STEPS, { batch: true });

	const isProcessing = $derived(hudState === "TRANSCRIBING" || hudState === "IDLE");

	const doneLabel = $derived(
		failed > 0
			? `${completed} done, ${failed} failed`
			: total > 1
				? `${completed} of ${total} transcribed`
				: "Transcript ready",
	);

	function handleStateEvent(ev: TranscribeStateEvent) {
		hudState = ev.state;
		if (ev.progress != null) {
			progress = ev.progress;
		}
		if (ev.processing_stage) {
			processingStage = ev.processing_stage;
		}
		if (ev.progress != null || ev.processing_stage) {
			capture.update(processingStage, progress);
		}
		if (ev.total_items != null) total = ev.total_items;
		if (ev.completed_items != null) completed = ev.completed_items;
		if (ev.failed_items != null) failed = ev.failed_items;
		if (ev.state === "ERROR") {
			errorText = ev.error ?? "Something went wrong.";
		}
		if (ev.state === "DONE" || ev.state === "ERROR") {
			capture.reset();
		}
	}

	async function handleClose() {
		try {
			await invoke("upload_hud_dismiss");
		} catch {
			// Backend hides the window; ignore errors.
		}
	}

	const unlisten: (() => void)[] = [];

	onMount(async () => {
		unlisten.push(
			await listen<TranscribeStateEvent>("transcribe://state-changed", (e) => {
				handleStateEvent(e.payload);
			}),
		);
	});

	onDestroy(() => {
		capture.reset();
		unlisten.forEach((u) => u());
	});
</script>

<svelte:head>
	<style>
		html,
		body {
			background: transparent;
			margin: 0;
			overflow: hidden;
		}
	</style>
</svelte:head>

<div
	class="flex w-60 items-center justify-between gap-2 rounded-md bg-panel py-2 pl-3 pr-2 shadow-ambient"
>
	{#if hudState === "DONE"}
		<div class="flex min-w-0 flex-1 items-center gap-2">
			<span class="inline-block h-2 w-2 shrink-0 rounded-full bg-success"></span>
			<span class="truncate sf-body-md-strong text-fg">{doneLabel}</span>
		</div>
	{:else if hudState === "ERROR"}
		<div class="flex min-w-0 flex-1 items-center gap-2">
			<RecordingStatusDot status="error" />
			<span class="truncate sf-body-md-strong text-destructive">{errorText}</span>
		</div>
	{:else if isProcessing}
		<div class="flex min-w-0 flex-1 items-center gap-2">
			{#if capture.loading}
				<span class="sf-body-md text-fg-dim"
					>{capture.stageLabel}<AnimatedEllipsis /></span
				>
			{:else}
				<ProgressBar progress={capture.percentExact} fluid />
			{/if}
		</div>
	{/if}

	<IconButton
		variant="normal"
		size="small"
		icon={Close}
		aria-label={hudState === "DONE" || hudState === "ERROR" ? "Dismiss" : "Hide progress"}
		onclick={handleClose}
	/>
</div>
