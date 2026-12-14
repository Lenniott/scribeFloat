import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createInvokeRouter } from '../../../test/ipcFixtures';
import SettingAdvanced from './setting_advanced.svelte';

const mockedInvoke = vi.mocked(invoke);

describe('setting_advanced.svelte', () => {
	beforeEach(() => {
		mockedInvoke.mockReset();
		mockedInvoke.mockImplementation(
			createInvokeRouter({
				settings_get_save_transcripts_as_markdown: false,
				note_library: {notes: [], policy: {enabled: false, holdingDays: 7, trashDays: 30}},
				settings_get_open_with_app_path: null,
				settings_get_dictate_auto_paste: true,
			}),
		);
	});

	it('has no batch Save button', async () => {
		render(SettingAdvanced);

		await waitFor(() => {
			expect(mockedInvoke).toHaveBeenCalledWith('settings_get_save_transcripts_as_markdown');
		});
		expect(screen.queryByRole('button', { name: 'Save' })).not.toBeInTheDocument();
	});

	it('persists markdown toggle immediately and reveals the open-with picker', async () => {
		render(SettingAdvanced);

		const toggle = await screen.findByRole('switch', { name: 'Save transcripts as Markdown' });
		await fireEvent.click(toggle);

		await waitFor(() => {
			expect(mockedInvoke).toHaveBeenCalledWith('settings_set_save_transcripts_as_markdown', {
				enabled: true,
			});
		});
		expect(screen.getAllByText('Open transcripts with').length).toBeGreaterThan(0);
	});

	it('shows a Saved toast after an auto-save', async () => {
		render(SettingAdvanced);

		const toggle = await screen.findByRole('switch', { name: 'Save transcripts as Markdown' });
		await fireEvent.click(toggle);

		await waitFor(() => {
			expect(screen.getByRole('status')).toHaveTextContent('Saved');
		});
	});

	it('loads and persists the dictate auto-paste toggle', async () => {
		render(SettingAdvanced);

		const toggle = await screen.findByRole('switch', { name: 'Auto-paste after Dictate' });
		expect(toggle).toHaveAttribute('aria-checked', 'true');

		await fireEvent.click(toggle);

		await waitFor(() => {
			expect(mockedInvoke).toHaveBeenCalledWith('settings_set_dictate_auto_paste', {
				enabled: false,
			});
		});
	});

	it('has no voice matching or embedding controls', async () => {
		const { container } = render(SettingAdvanced);

		await waitFor(() => {
			expect(mockedInvoke).toHaveBeenCalledWith('settings_get_save_transcripts_as_markdown');
		});
		expect(container.textContent).not.toMatch(/voice|embedding|sensitivity|vector/i);
		const commands = mockedInvoke.mock.calls.map(([cmd]) => cmd);
		expect(commands.some((cmd) => String(cmd).includes('voice'))).toBe(false);
	});
});
