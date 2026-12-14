import { invoke } from '@tauri-apps/api/core';
import { DEFAULT_TRANSCRIPT_CLEANER_PROMPT } from '$lib/prompts';

export async function loadCleanerPrompt(): Promise<string> {
	const override = await invoke<string | null>('settings_get_transcript_cleaner_prompt');
	return override?.trim() || DEFAULT_TRANSCRIPT_CLEANER_PROMPT;
}

export function saveCleanerPrompt(prompt: string | null): Promise<void> {
	const override = prompt?.trim();
	return invoke('settings_set_transcript_cleaner_prompt', {
		prompt: override && override !== DEFAULT_TRANSCRIPT_CLEANER_PROMPT ? override : null,
	});
}
