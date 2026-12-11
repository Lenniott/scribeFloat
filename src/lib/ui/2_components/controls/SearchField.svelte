<script lang="ts">
	import { Search } from 'lucide-svelte';

	let {
		label,
		value = $bindable(''),
		placeholder = '',
	}: {
		/** Accessible name; visually hidden because the icon and placeholder carry the meaning. */
		label: string;
		value?: string;
		placeholder?: string;
	} = $props();

	const fieldId = $props.id();
</script>

<form class="relative min-w-0" role="search" onsubmit={(e) => e.preventDefault()}>
	<label class="sr-only" for={fieldId}>{label}</label>
	<Search
		class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-fg-dim"
		size={16}
		aria-hidden="true"
	/>
	<input
		id={fieldId}
		type="search"
		bind:value
		{placeholder}
		autocomplete="off"
		spellcheck="false"
		class="sf-input h-10 w-full py-2 pr-2 pl-8 placeholder:text-fg-muted"
		onkeydown={(e) => {
			if (e.key === 'Escape' && value) {
				e.preventDefault();
				value = '';
			}
		}}
	/>
</form>
