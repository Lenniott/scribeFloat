import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { expect, it, vi } from 'vitest';
import { DEFAULT_TRANSCRIPT_CLEANER_PROMPT } from '$lib/prompts';
import TranscriptCleanerSettings from './TranscriptCleanerSettings.svelte';

it('saves a custom prompt and restores the bundled default', async () => {
	const ipc = vi.mocked(invoke);
	let saved: string | null = null;
	ipc.mockImplementation(async (command, args) => {
		if (command === 'settings_get_transcript_cleaner_prompt') return saved;
		if (command === 'settings_set_transcript_cleaner_prompt') {
			saved = (args as { prompt: string | null }).prompt;
			return;
		}
		throw new Error(command);
	});
	render(TranscriptCleanerSettings);

	const editor = await screen.findByRole('textbox', { name: 'Transcript cleaner prompt' });
	expect(editor).toHaveValue(DEFAULT_TRANSCRIPT_CLEANER_PROMPT);
	await fireEvent.input(editor, { target: { value: 'Keep the original wording.' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save prompt' }));
	await waitFor(() => expect(saved).toBe('Keep the original wording.'));

	await fireEvent.click(screen.getByRole('button', { name: 'Restore default' }));
	await waitFor(() => expect(editor).toHaveValue(DEFAULT_TRANSCRIPT_CLEANER_PROMPT));
	expect(saved).toBeNull();
});
