import { describe, expect, it } from 'vitest';
import {
	DEFAULT_TRANSCRIPT_CLEANER_PROMPT,
	composeTranscriptCleanerPayload
} from './transcriptCleaner';

describe('transcriptCleaner', () => {
	it('exposes a non-empty default prompt with core rules', () => {
		expect(DEFAULT_TRANSCRIPT_CLEANER_PROMPT.length).toBeGreaterThan(200);
		expect(DEFAULT_TRANSCRIPT_CLEANER_PROMPT.startsWith('Your job is to clean up the transcription')).toBe(true);
		expect(DEFAULT_TRANSCRIPT_CLEANER_PROMPT).toContain('Do not introduce new words');
		expect(DEFAULT_TRANSCRIPT_CLEANER_PROMPT).toContain('Remove filler sounds');
		expect(DEFAULT_TRANSCRIPT_CLEANER_PROMPT).toContain('Single words and short phrases');
	});

	it('compose returns prompt only when transcript is empty', () => {
		expect(composeTranscriptCleanerPayload('   ')).toBe(
			DEFAULT_TRANSCRIPT_CLEANER_PROMPT.trimEnd()
		);
	});

	it('compose appends transcript under a clear delimiter', () => {
		const out = composeTranscriptCleanerPayload('um hello world');
		expect(out.startsWith(DEFAULT_TRANSCRIPT_CLEANER_PROMPT.trimEnd())).toBe(true);
		expect(out).toContain('---');
		expect(out).toContain('## Transcript');
		expect(out.trimEnd().endsWith('um hello world')).toBe(true);
	});

	it('compose accepts an overridden prompt', () => {
		const out = composeTranscriptCleanerPayload('hi', 'Clean this.');
		expect(out.startsWith('Clean this.')).toBe(true);
		expect(out).toContain('hi');
	});
});
