<script lang="ts">
	import { onDestroy, onMount } from "svelte";
	import { invoke } from "@tauri-apps/api/core";
	import { listen } from "@tauri-apps/api/event";
	import { X as Close } from "lucide-svelte";
	import AnimatedEllipsis from "@primitives/display/AnimatedEllipsis.svelte";
	import RecordingStatusDot from "@primitives/display/StatusDot.svelte";
	import IconButton from "@components/controls/IconButton.svelte";
	import Button from "@components/controls/Button.svelte";
	import ProgressBar from "@primitives/display/ProgressBar.svelte";
	import { UPLOAD_STEPS, type ProcessingStage } from "@utils/processingFeedback";
	import { createCaptureProgress } from "@stores/captureProgress.svelte";

	type TranscribeState = "IDLE" | "TRANSCRIBING" | "DONE" | "ERROR";

	type StagedOsAudio = {
		path: string;
		displayName: string;
	};

	type TranscribeStateEvent = {
		state: TranscribeState;
		progress?: number;
		processing_stage?: ProcessingStage;
		total_items?: number;
		completed_items?: number;
		failed_items?: number;
		error?: string;
	};

	let staged = $state<StagedOsAudio | null>(null);
	let hudState = $state<TranscribeState>("IDLE");
	let errorText = $state("");
	let progress = 0;
	let processingStage: ProcessingStage = "LOADING_MODEL";
	let isDragging = $state(false);
	let startError = $state("");

	const capture = createCaptureProgress(UPLOAD_STEPS, { batch: true });
	const isProcessing = $derived(hudState === "TRANSCRIBING");
	const canStage = $derived(!isProcessing);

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
		if (ev.state === "ERROR") {
			errorText = ev.error ?? "Something went wrong.";
		}
		if (ev.state === "DONE" || ev.state === "ERROR") {
			capture.reset();
		}
	}

	async function refreshStaged() {
		try {
			staged = await invoke<StagedOsAudio | null>("upload_hud_get_staged");
		} catch {
			staged = null;
		}
	}

	async function stagePath(path: string) {
		if (!canStage || !path) return;
		startError = "";
		try {
			staged = await invoke<StagedOsAudio>("upload_hud_stage_path", { path });
		} catch (e) {
			startError = String(e);
		}
	}

	function handleDrop(event: DragEvent) {
		event.preventDefault();
		isDragging = false;
		if (!canStage) return;
		const dropped = Array.from(event.dataTransfer?.files ?? [])
			.map((file) => (file as File & { path?: string }).path ?? "")
			.filter(Boolean);
		const first = dropped[0];
		if (first) {
			void stagePath(first);
		}
	}

	function handleDragOver(event: DragEvent) {
		event.preventDefault();
		if (canStage) isDragging = true;
	}

	function handleDragLeave(event: DragEvent) {
		const nextTarget = event.relatedTarget;
		if (nextTarget instanceof Node && event.currentTarget instanceof Node) {
			if (event.currentTarget.contains(nextTarget)) return;
		}
		isDragging = false;
	}

	async function handleStart() {
		startError = "";
		try {
			await invoke("upload_hud_start");
			hudState = "TRANSCRIBING";
			capture.reset();
			capture.update("LOADING_MODEL", 0);
		} catch (e) {
			startError = String(e);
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
		await refreshStaged();
		unlisten.push(
			await listen<TranscribeStateEvent>("transcribe://state-changed", (e) => {
				handleStateEvent(e.payload);
			}),
		);
		unlisten.push(
			await listen<StagedOsAudio>("upload-hud://staged", (e) => {
				staged = e.payload;
				startError = "";
				if (hudState !== "TRANSCRIBING") {
					hudState = "IDLE";
					errorText = "";
				}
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
	class="flex h-full w-[300px] flex-col gap-2 rounded-md bg-panel p-3 shadow-ambient"
	ondragenter={handleDragOver}
	ondragover={handleDragOver}
	ondragleave={handleDragLeave}
	ondrop={handleDrop}
	role="region"
	aria-label="Upload audio"
>
	<div class="flex items-start justify-between gap-2">
		<div class="min-w-0 flex-1">
			<p class="sf-label-md text-fg">Upload</p>
			<p class="sf-body-sm text-fg-dim">One audio file</p>
		</div>
		<IconButton
			variant="normal"
			size="small"
			icon={Close}
			aria-label="Dismiss"
			onclick={handleClose}
		/>
	</div>

	{#if hudState === "DONE"}
		<div class="flex min-h-0 flex-1 items-center gap-2">
			<span class="inline-block h-2 w-2 shrink-0 rounded-full bg-success"></span>
			<span class="truncate sf-body-md-strong text-fg">Transcript ready</span>
		</div>
	{:else if hudState === "ERROR"}
		<div class="flex min-h-0 flex-1 items-center gap-2">
			<RecordingStatusDot status="error" />
			<span class="truncate sf-body-md-strong text-destructive">{errorText}</span>
		</div>
	{:else if isProcessing}
		<div class="flex min-h-0 flex-1 flex-col justify-center gap-2">
			{#if capture.loading}
				<span class="sf-body-md text-fg-dim"
					>{capture.stageLabel}<AnimatedEllipsis /></span
				>
			{:else}
				<ProgressBar progress={capture.percentExact} fluid />
			{/if}
			{#if staged}
				<span class="truncate sf-body-sm text-fg-dim">{staged.displayName}</span>
			{/if}
		</div>
	{:else}
		<div
			class="flex min-h-0 flex-1 flex-col justify-center rounded-md border border-dashed px-2 py-2 {isDragging
				? 'border-brand bg-fill'
				: 'border-rim'}"
		>
			{#if staged}
				<span class="truncate sf-body-md-strong text-fg">{staged.displayName}</span>
				<span class="sf-body-sm text-fg-dim">Drop another file to replace</span>
			{:else}
				<span class="sf-body-md text-fg-dim">Drop an audio file here</span>
			{/if}
		</div>
		{#if startError}
			<p class="truncate sf-body-sm text-destructive">{startError}</p>
		{/if}
		<Button
			variant="primary"
			size="small"
			class="w-full"
			disabled={!staged}
			onclick={() => void handleStart()}
		>
			Transcribe
		</Button>
	{/if}
</div>
