import { invoke } from '@tauri-apps/api/core';

export const captures = { scribe: 'Record', dictate: 'Dictate', transcribe: 'Upload', written: 'Written' };
export type Capture = keyof typeof captures;
export type Concept = { id: string; text: string; scope: 'all' | 'include' | 'exclude'; speakers: string[]; captures: Capture[] };
export type Domain = {
	id: string; name: string; description: string; keywords: string[]; concepts: Concept[];
	threshold: number; fromDate: string | null; toDate: string | null; minSpeakers: number | null; maxSpeakers: number | null;
};
export type Decision = 'linked' | 'rejected';
export type Membership = { domainId: string; noteId: string; decision: Decision };
export type Catalog = { domains: Domain[]; decisions: Membership[] };
export type Lifecycle = { id: string; title: string; manualKeep: boolean; linked: boolean; trashedAt: number | null; unkeptSince: number };
export type Policy = { holdingDays: number; trashDays: number; enabled: boolean };
export type Library = { notes: Lifecycle[]; policy: Policy };
export type Evidence = { conceptId: string; chunkId: string; before: string | null; after: string | null; noteId: string; text: string; speaker: string | null; startMs: number | null; score: number };
export type Review = {
	suggestions: { noteId: string; score: number | null; keywords: string[]; passage: Evidence | null }[];
	evidence: Evidence[];
	overlap: { left: string; right: string; similarity: number; shared: number }[];
};
export function newDomain(): Domain {
	return { id: crypto.randomUUID(), name: '', description: '', keywords: [], concepts: [], threshold: 0.65, fromDate: null, toDate: null, minSpeakers: null, maxSpeakers: null };
}
export function newConcept(): Concept {
	return { id: crypto.randomUUID(), text: '', scope: 'all', speakers: [], captures: [] };
}
export const catalog = () => invoke<Catalog>('domain_catalog');
export const library = () => invoke<Library>('note_library');
export const saveDomain = (domain: Domain) => invoke<void>('domain_save', { domain });
export const decide = (domainId: string, noteId: string, decision: Decision | null) =>
	invoke<void>('domain_decide', { domainId, noteId, decision });
export const preview = (domain: Domain) => invoke<Review>('domain_preview', { domain });
export const keepNotes = (ids: string[], keep: boolean) => invoke<void>('note_keep', { ids, keep });
export const restore = (id: string) => invoke<void>('note_restore', { id });
export const setPolicy = (policy: Policy) => invoke<void>('retention_save', { policy });
export const scoreLabel = (value: number) => value.toFixed(2);
