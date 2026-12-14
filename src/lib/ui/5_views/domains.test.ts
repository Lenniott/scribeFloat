import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import { expect, it, vi } from 'vitest';
import { type Catalog, type Domain, type Membership } from '@services/domains';
import Domains from './domains.svelte';
import NoteDomains from '@sections/NoteDomains.svelte';

it('creates a Domain, links on either screen and shows the same membership after reopening', async () => {
	const data: Catalog = { domains: [], decisions: [] };
	vi.mocked(invoke).mockImplementation(async (command, payload) => {
		const args = payload as Record<string, unknown>;
		switch (command) {
			case 'domain_catalog': return structuredClone(data);
			case 'note_library': return { notes: [{ id: 'a', title: 'Interview', manualKeep: false, linked: data.decisions.length > 0, trashedAt: null }], policy: {} };
			case 'settings_get_input_labels': return ['Mic','Speaker'];
			case 'settings_get_user_display_name': return 'You';
			case 'speaker_names_list': return [];
			case 'domain_preview': return { suggestions: [], evidence: [], overlap: [] };
			case 'domain_save': data.domains.push(structuredClone(args.domain as Domain)); return;
			case 'domain_decide': data.decisions = args.decision ? [args as Membership] : []; return;
			default: throw Error(String(command));
		}
	});
	const view = render(Domains);
	await fireEvent.input(await screen.findByRole('textbox', { name: 'Name' }), { target: { value: 'Product UX' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Save domain' }));
	await fireEvent.change(await screen.findByRole('combobox', { name: 'Note to link' }), { target: { value: 'a' } });
	await fireEvent.click(screen.getByRole('button', { name: 'Link note' }));
	await waitFor(() => expect(screen.getByRole('button', { name: 'Unlink' })).toBeEnabled());
	view.unmount();
	const note = render(NoteDomains, { id: 'a' });
	await fireEvent.click(await screen.findByRole('button', { name: 'Unlink' }));
	await fireEvent.click(await screen.findByRole('button', { name: 'Link' }));
	await waitFor(() => expect(screen.getByRole('button', { name: 'Unlink' })).toBeEnabled());
	note.unmount();
	render(Domains);
	expect(await screen.findByRole('link', { name: 'Interview' })).toHaveAttribute('href', '/notes/a');
});
