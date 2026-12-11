/** Vitest stand-in for SvelteKit's `$app/navigation`, which only exists inside a Kit build. */
export async function goto(_url: string | URL): Promise<void> {}
