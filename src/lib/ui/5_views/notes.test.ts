import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { NoteSearchHit } from '@services/historyActions';
import { historyFixtures } from '../../../test/ipcFixtures';
import NotesView from './notes.svelte';

const mockedInvoke = vi.mocked(invoke);

function hit(id: string, word: string): NoteSearchHit {
	return {
		id,
		rank: -1,
		part: { kind: 'line', index: 0 },
		snippet: [
			{ text: 'about ', hit: false },
			{ text: word, hit: true },
		],
	};
}

function renderNotes() {
	return render(NotesView, {
		props: {
			allItems: historyFixtures.mixedList(),
			loading: false,
			oncopy: vi.fn(),
			onopen: vi.fn(),
			ondelete: vi.fn(),
			onrefresh: vi.fn(),
		},
	});
}

describe('notes.svelte search', () => {
	let hits: NoteSearchHit[] = [];

	beforeEach(() => {
		hits = [];
		mockedInvoke.mockReset();
		mockedInvoke.mockImplementation(async (cmd: string) => {
			if (cmd === 'notes_search') return hits;
			if (cmd === 'history_tag_vocabulary') return [];
			return undefined;
		});
	});

	it('narrows the list to hits in rank order and shows snippets', async () => {
		hits = [hit('written-1', 'budget'), hit('store-scribe-1', 'budget')];
		renderNotes();

		await fireEvent.input(screen.getByRole('searchbox', { name: 'Search notes' }), {
			target: { value: 'budg' },
		});

		await waitFor(() => {
			expect(screen.getAllByTestId('search-snippet')).toHaveLength(2);
		});
		expect(mockedInvoke).toHaveBeenCalledWith('notes_search', { query: 'budg' });
		const titles = screen.getAllByRole('listitem').map((li) => li.querySelector('button')?.textContent?.trim());
		expect(titles).toEqual(['Meeting notes', 'Test note']);
	});

	it('says so when nothing matches, and restores the list when cleared', async () => {
		renderNotes();
		const box = screen.getByRole('searchbox', { name: 'Search notes' });

		await fireEvent.input(box, { target: { value: 'zebra ' } });
		await waitFor(() => {
			expect(screen.getByText('No notes match “zebra”.')).toBeInTheDocument();
		});

		await fireEvent.keyDown(box, { key: 'Escape' });
		await waitFor(() => {
			expect(screen.getAllByRole('listitem')).toHaveLength(historyFixtures.mixedList().length);
		});
	});

	it('shows a failed import with a working retry', async () => {
		mockedInvoke.mockImplementation(async (cmd: string) => {
			if (cmd === 'notes_import_status') {
				return { state: 'failed', folder: '/save', error: 'disk unreadable' };
			}
			if (cmd === 'history_tag_vocabulary') return [];
			return undefined;
		});
		renderNotes();

		await waitFor(() => {
			expect(screen.getByRole('alert')).toHaveTextContent('disk unreadable');
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
		expect(mockedInvoke).toHaveBeenCalledWith('notes_retry_import');
	});

	it('combines search with the capture tabs', async () => {
		hits = [hit('written-1', 'budget'), hit('store-scribe-1', 'budget')];
		renderNotes();

		await fireEvent.input(screen.getByRole('searchbox', { name: 'Search notes' }), {
			target: { value: 'budget ' },
		});
		await waitFor(() => {
			expect(screen.getAllByTestId('search-snippet')).toHaveLength(2);
		});

		await fireEvent.click(screen.getByRole('tab', { name: 'Written' }));
		expect(screen.getAllByRole('listitem')).toHaveLength(1);
		expect(screen.getByRole('button', { name: 'Meeting notes' })).toBeInTheDocument();
	});
});
