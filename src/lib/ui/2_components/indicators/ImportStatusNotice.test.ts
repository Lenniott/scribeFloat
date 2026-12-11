import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import ImportStatusNotice from './ImportStatusNotice.svelte';

describe('ImportStatusNotice', () => {
	it('shows progress while running', () => {
		render(ImportStatusNotice, {
			props: {
				status: { state: 'running', folder: '/save', done: 100, total: 450 },
				onretry: vi.fn(),
			},
		});
		expect(screen.getByRole('status')).toHaveTextContent('Importing your existing notes… 100 of 450');
	});

	it('explains a failure and retries on request', async () => {
		const onretry = vi.fn();
		render(ImportStatusNotice, {
			props: {
				status: { state: 'failed', folder: '/save', error: 'read legacy history.jsonl' },
				onretry,
			},
		});
		expect(screen.getByRole('alert')).toHaveTextContent('read legacy history.jsonl');
		await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
		expect(onretry).toHaveBeenCalledOnce();
	});

	it('renders nothing once done', () => {
		const { container } = render(ImportStatusNotice, {
			props: { status: { state: 'done', folder: '/save', imported: 3 }, onretry: vi.fn() },
		});
		expect(screen.queryByRole('status')).not.toBeInTheDocument();
		expect(screen.queryByRole('alert')).not.toBeInTheDocument();
		expect(container).toHaveTextContent('');
	});
});
