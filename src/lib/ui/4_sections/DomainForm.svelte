<script lang="ts">
	import { onMount } from 'svelte';
	import { invoke } from '@tauri-apps/api/core';
	import Button from '@components/controls/Button.svelte';
	import { newConcept, captures, type Domain, type Capture } from '@services/domains';
	let { domain = $bindable() }: { domain: Domain } = $props();
	let names = $state<string[]>(['You', 'In', 'Out']);
	let display = $state<Record<string,string>>({ You: 'You', In: 'Mic', Out: 'Speaker' });
	let error = $state('');
	const input = 'sf-input mt-1 block w-full px-2.5 py-1.5';
	onMount(() => {
		void Promise.all([
			invoke<{name:string}[]>('speaker_names_list'), invoke<[string,string]>('settings_get_input_labels'),
			invoke<string>('settings_get_user_display_name'),
		]).then(([rows, [input, output], you]) => {
			names = [...new Set(['You', 'In', 'Out', ...rows.map(r => r.name)])];
			display = { You: you || 'You', In: input, Out: output };
		}).catch(() => error = 'Could not load speaker names.');
	});
</script>
<div class="space-y-4 sf-label-md">
	<label class="block">Name<input class={input} bind:value={domain.name} placeholder="Product experience" /></label>
	<label class="block">Description<textarea class={input} rows="2" bind:value={domain.description}></textarea></label>
	<label class="block">Keywords <span class="text-fg-muted">(comma-separated)</span>
		<input class={input} value={domain.keywords.join(',')} oninput={e => domain.keywords = e.currentTarget.value.split(',')} />
	</label>
	<details class="rounded-md border border-card p-3"><summary class="cursor-pointer">Note filters</summary>
		<div class="mt-3 grid grid-cols-2 gap-3">
			<label>From<input class={input} type="date" value={domain.fromDate ?? ''} onchange={e => domain.fromDate = e.currentTarget.value || null}/></label>
			<label>Through<input class={input} type="date" value={domain.toDate ?? ''} onchange={e => domain.toDate = e.currentTarget.value || null}/></label>
			<label>Min. speakers<input class={input} type="number" min="0" value={domain.minSpeakers} oninput={e => domain.minSpeakers = e.currentTarget.value ? e.currentTarget.valueAsNumber : null} /></label>
			<label>Max. speakers<input class={input} type="number" min="0" value={domain.maxSpeakers} oninput={e => domain.maxSpeakers = e.currentTarget.value ? e.currentTarget.valueAsNumber : null} /></label>
		</div>
	</details>
	<div class="flex items-center justify-between"><h3 class="sf-section-label">Semantic concepts</h3>
		<Button size="small" onclick={() => domain.concepts.push(newConcept())}>Add concept</Button>
	</div>
	{#each domain.concepts as concept, i (concept.id)}
		<fieldset class="space-y-3 rounded-md border border-card p-3">
			<label class="block">Concept {i + 1}<textarea class={input} rows="2" bind:value={concept.text} placeholder="People struggle to find settings"></textarea></label>
			<label class="block">Passages<select class={input} bind:value={concept.scope}>
				<option value="all">All passages</option><option value="include">Include any selected</option><option value="exclude">Exclude any selected</option>
			</select></label>
			{#if concept.scope !== 'all'}
				{#if error}<p role="alert" class="text-destructive">{error}</p>{/if}
				<fieldset><legend class="sf-field-label mb-1">Speakers</legend><div class="flex flex-wrap gap-3">
					{#each [...new Set([...names, ...concept.speakers])] as name}
						<label><input type="checkbox" value={name} bind:group={concept.speakers} /> {display[name] ?? name}</label>
					{/each}
				</div></fieldset>
				<fieldset><legend class="sf-field-label mb-1">Capture methods</legend><div class="flex flex-wrap gap-3">
					{#each Object.keys(captures) as kind}
						<label><input type="checkbox" value={kind} bind:group={concept.captures} /> {captures[kind as Capture]}</label>
					{/each}
				</div></fieldset>
			{/if}
			<Button size="small" variant="ghost" onclick={() => domain.concepts.splice(i, 1)}>Remove concept</Button>
		</fieldset>
	{/each}
</div>
