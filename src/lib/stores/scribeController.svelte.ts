import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { appState } from './appState.svelte';
import { buildMicOptions, resolveSelectedMic } from '@utils/micOptions';
import { RECORD_STEPS, type ProcessingStage } from '@utils/processingFeedback';
import { createCaptureProgress } from './captureProgress.svelte';

export type ScribePhase = 'idle' | 'recording' | 'transcribing';

export type LiveSegment = { start_ms: number; end_ms: number; text: string };

type ScribePayload = {
	state: string;
	error?: string;
	progress?: number;
	processing_stage?: ProcessingStage;
};

type LiveSegmentsPayload = {
	segments: LiveSegment[];
	transcribing?: boolean;
};

class ScribeController {
	phase = $state<ScribePhase>('idle');
	elapsedMs = $state(0);
	audioLevel = $state(0);
	speakerLevel = $state(0);
	selectedMic = $state('');
	captureSpeaker = $state(false);
	includeTimestamps = $state(true);
	micOptions = $state([{ value: '', label: 'System Default' }]);
	errorMessage = $state('');
	progress = $state(0);
	processingStage = $state<ProcessingStage>('LOADING_MODEL');
	/** Display progress for the transcribing bar — monotonic, glide-paced. */
	display = createCaptureProgress(RECORD_STEPS, { estimateKey: 'scribe-transcribe' });
	/** Set when a transcript was attached; note editor clears after handling. */
	transcriptReadyNoteId = $state<string | null>(null);
	/** Non-authoritative capture preview (ADR-0016); cleared on stop/discard/error/DONE. */
	liveSegments = $state<LiveSegment[]>([]);
	liveTranscribing = $state(false);

	private timerInterval: ReturnType<typeof setInterval> | null = null;
	private awaitingAttach = false;
	private unlisteners: UnlistenFn[] = [];
	private initialized = false;

	elapsedSeconds = $derived(Math.floor(this.elapsedMs / 1000));
	/** Mic/speaker controls are unavailable only while transcribing. */
	captureSettingsLocked = $derived(this.phase === 'transcribing');

	async init() {
		if (this.initialized) return;
		this.initialized = true;
		await this.loadSettings();
		this.unlisteners.push(
			await listen<ScribePayload>('scribe://state-changed', (e) =>
				this.handleScribeEvent(e.payload),
			),
			await listen<{ device: string }>('scribe://mic-fallback', (e) => {
				this.selectedMic = e.payload.device;
				void this.refreshMicOptions();
			}),
			await listen<number>('scribe://audio-level', (e) => {
				this.audioLevel = e.payload;
			}),
			await listen<number>('scribe://speaker-level', (e) => {
				this.speakerLevel = e.payload;
			}),
			await listen<LiveSegmentsPayload>('scribe://live-segments', (e) =>
				this.handleLiveSegments(e.payload),
			),
			await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
				if (focused) void this.refreshMicOptions();
			}),
		);
	}

	destroy() {
		for (const ul of this.unlisteners) ul();
		this.unlisteners = [];
		this.stopTimer();
		this.initialized = false;
	}

	clearTranscriptReady() {
		this.transcriptReadyNoteId = null;
	}

	clearLivePreview() {
		this.liveSegments = [];
		this.liveTranscribing = false;
	}

	isRecordingToNote(noteId: string): boolean {
		return this.phase === 'recording' && appState.scribeNoteId === noteId;
	}

	async loadSettings() {
		this.includeTimestamps = await invoke<boolean>('scribe_get_include_timestamps').catch(() => true);
		await this.refreshMicOptions();
		const [preferredMic] = await invoke<[string | null, string | null]>(
			'settings_get_preferred_audio_devices',
		).catch(() => [null, null] as [string | null, string | null]);
		this.selectedMic = preferredMic ?? '';
		this.captureSpeaker = await invoke<boolean>('settings_get_scribe_capture_speaker').catch(
			() => false,
		);
	}

	async refreshMicOptions() {
		const devices = await invoke<string[]>('scribe_list_input_devices').catch(() => []);
		this.micOptions = buildMicOptions(devices);
		this.selectedMic = resolveSelectedMic(this.selectedMic, devices);
	}

	async setMic(mic: string) {
		const [, preferredSpeaker] = await invoke<[string | null, string | null]>(
			'settings_get_preferred_audio_devices',
		).catch(() => [null, null] as [string | null, string | null]);

		if (this.phase === 'recording') {
			try {
				await invoke('scribe_switch_mic', { device: mic });
				await invoke('settings_set_preferred_audio_devices', {
					preferredInputDevice: mic || null,
					preferredSpeakerDevice: preferredSpeaker,
				});
				this.selectedMic = mic;
			} catch (e) {
				this.errorMessage = String(e);
				await this.refreshMicOptions();
			}
			return;
		}

		await invoke('settings_set_preferred_audio_devices', {
			preferredInputDevice: mic || null,
			preferredSpeakerDevice: preferredSpeaker,
		}).catch(() => {});

		this.selectedMic = mic;
	}

	/** Idle: persist default. Recording: session-only toggle via backend. */
	async setSpeakerCapture(enabled: boolean) {
		if (this.phase === 'transcribing') return;

		if (this.phase === 'recording') {
			try {
				await invoke('scribe_toggle_speaker_capture', { enabled });
				this.captureSpeaker = enabled;
			} catch (e) {
				this.errorMessage = String(e);
				throw e;
			}
			return;
		}

		try {
			await invoke('settings_set_scribe_capture_speaker', { enabled });
			this.captureSpeaker = enabled;
		} catch (e) {
			this.errorMessage = String(e);
			throw e;
		}
	}

	async startRecording(noteId: string) {
		if (this.phase !== 'idle') return;
		this.errorMessage = '';
		this.clearLivePreview();
		await invoke('scribe_set_attach_note', { noteId });
		await invoke('scribe_start', {
			preferredMic: this.selectedMic || null,
			preferredSpeaker: null,
			captureSpeaker: this.captureSpeaker,
		});
		appState.scribeNoteId = noteId;
		this.phase = 'recording';
		this.startTimer();
	}

	async stopAndSave() {
		if (this.phase !== 'recording') return;
		this.clearLivePreview();
		this.phase = 'transcribing';
		this.progress = 0;
		this.processingStage = 'PREPARING_AUDIO';
		this.display.reset();
		// Rough transcribe-phase estimate from the recording length (model load
		// is a separate loading phase); the store corrects it from past runs.
		this.display.begin(2 + 0.3 * this.elapsedSeconds);
		// Label the wait truthfully from the first frame — the backend's
		// PREPARING_AUDIO event follows, but only after the stop IPC lands.
		this.display.update('PREPARING_AUDIO', 0);
		this.stopTimer();
		this.audioLevel = 0;
		this.speakerLevel = 0;
		this.awaitingAttach = true;
		appState.scribeAwaitingAttach = true;
		try {
			await invoke('scribe_stop_and_save', { title: null });
		} catch (e) {
			this.awaitingAttach = false;
			appState.scribeAwaitingAttach = false;
			this.phase = 'idle';
			this.errorMessage = String(e);
		}
	}

	async discard() {
		this.clearLivePreview();
		this.stopTimer();
		this.audioLevel = 0;
		this.speakerLevel = 0;
		this.awaitingAttach = false;
		appState.scribeNoteId = null;
		appState.scribeAwaitingAttach = false;
		await invoke('scribe_set_attach_note', { noteId: null }).catch(() => {});
		await invoke('scribe_cancel').catch(() => {});
		this.phase = 'idle';
		void this.reloadSpeakerDefault();
	}

	private async reloadSpeakerDefault() {
		this.captureSpeaker = await invoke<boolean>('settings_get_scribe_capture_speaker').catch(
			() => false,
		);
	}

	private startTimer() {
		this.stopTimer();
		const start = Date.now();
		this.elapsedMs = 0;
		this.timerInterval = setInterval(() => {
			this.elapsedMs = Date.now() - start;
		}, 100);
	}

	private stopTimer() {
		if (this.timerInterval) {
			clearInterval(this.timerInterval);
			this.timerInterval = null;
		}
	}

	private handleLiveSegments(p: LiveSegmentsPayload) {
		if (this.phase !== 'recording') return;
		if (p.transcribing) {
			this.liveTranscribing = true;
			return;
		}
		this.liveTranscribing = false;
		if (p.segments.length) {
			this.liveSegments = [...this.liveSegments, ...p.segments];
		}
	}

	private async handleDone() {
		if (!this.awaitingAttach) return;
		this.clearLivePreview();
		const noteId = appState.scribeNoteId;
		this.awaitingAttach = false;
		appState.scribeAwaitingAttach = false;
		appState.scribeNoteId = null;
		this.phase = 'idle';
		void this.reloadSpeakerDefault();
		if (!noteId) return;
		try {
			await invoke('note_attach_transcript', { id: noteId });
			this.transcriptReadyNoteId = noteId;
		} catch (e) {
			this.errorMessage = String(e);
		}
	}

	private handleScribeEvent(p: ScribePayload) {
		if (p.progress != null) {
			this.progress = p.progress;
			if (p.progress >= 0.05 && this.processingStage === 'LOADING_MODEL') {
				this.processingStage = 'TRANSCRIBING_AUDIO';
			}
		}
		if (p.processing_stage) {
			this.processingStage = p.processing_stage;
		}
		if (p.progress != null || p.processing_stage) {
			this.display.update(this.processingStage, this.progress);
		}

		switch (p.state) {
			case 'IDLE':
				if (!this.awaitingAttach) {
					this.clearLivePreview();
					this.phase = 'idle';
					this.progress = 0;
					this.processingStage = 'LOADING_MODEL';
					this.display.reset();
					this.stopTimer();
					this.audioLevel = 0;
					this.speakerLevel = 0;
					appState.scribeNoteId = null;
					void this.reloadSpeakerDefault();
				}
				break;
			case 'RECORDING':
				this.phase = 'recording';
				if (!this.timerInterval) this.startTimer();
				break;
			case 'TRANSCRIBING':
				this.clearLivePreview();
				this.phase = 'transcribing';
				this.stopTimer();
				this.audioLevel = 0;
				this.speakerLevel = 0;
				break;
			case 'DONE':
				this.progress = 1;
				this.display.complete();
				void this.handleDone();
				break;
			case 'ERROR':
				this.clearLivePreview();
				this.awaitingAttach = false;
				appState.scribeNoteId = null;
				appState.scribeAwaitingAttach = false;
				this.phase = 'idle';
				this.display.reset();
				this.stopTimer();
				this.errorMessage = p.error ?? 'Recording failed';
				void this.reloadSpeakerDefault();
				break;
		}
	}
}

export const scribe = new ScribeController();
