<script lang="ts">
  import { uuidV4, uuidV7, styleUuid, inspectUuid } from '$lib/devutils/uuid';
  import { relative } from '$lib/devutils/time';
  import CopyButton from './CopyButton.svelte';

  let version = $state<4 | 7>(4);
  let count = $state(5);
  let upper = $state(false);
  let hyphens = $state(true);
  let braces = $state(false);
  let raw = $state<string[]>([]);
  let inspectInput = $state('');

  function generate() {
    const n = Math.max(1, Math.min(1000, Math.floor(count) || 1));
    raw = Array.from({ length: n }, () => (version === 4 ? uuidV4() : uuidV7()));
  }

  // Fresh ones on open and whenever the version changes.
  $effect(() => {
    void version;
    generate();
  });

  let output = $derived(raw.map((id) => styleUuid(id, { upper, hyphens, braces })).join('\n'));
  let info = $derived(inspectInput.trim() ? inspectUuid(inspectInput) : null);
</script>

<div class="du-head">
  <h2>UUID</h2>
  <div class="du-seg">
    <button class:on={version === 4} onclick={() => (version = 4)} title="Random">v4</button>
    <button class:on={version === 7} onclick={() => (version = 7)} title="Starts with the time, so they sort in creation order (good database keys)">v7</button>
  </div>
  <label class="du-check">How many <input class="du-input count" type="number" min="1" max="1000" bind:value={count} /></label>
  <label class="du-check"><input type="checkbox" bind:checked={upper} /> Uppercase</label>
  <label class="du-check"><input type="checkbox" bind:checked={hyphens} /> Hyphens</label>
  <label class="du-check"><input type="checkbox" bind:checked={braces} /> {'{Braces}'}</label>
  <span class="du-spacer"></span>
  <button class="du-btn primary" onclick={generate}>Generate</button>
  <CopyButton text={output} label={raw.length > 1 ? 'Copy all' : 'Copy'} />
</div>

<textarea class="du-text out" readonly value={output} spellcheck="false"></textarea>
<p class="du-note">
  {version === 4 ? 'v4: 122 random bits.' : 'v7: the first 48 bits are the creation time in milliseconds, the rest random. They sort by when they were made.'}
</p>

<div>
  <div class="du-label">Inspect a UUID</div>
  <input class="du-input" bind:value={inspectInput} placeholder="Paste a UUID to see its version and time" spellcheck="false" />
  {#if inspectInput.trim()}
    {#if info}
      <div class="du-rows inspect">
        <span class="k">Version</span><span class="v">{info.version}</span><span></span>
        <span class="k">Variant</span><span class="v">{info.variant}</span><span></span>
        {#if info.time}
          <span class="k">Created</span>
          <span class="v">{info.time.toLocaleString()} · {relative(info.time)}</span>
          <CopyButton text={info.time.toISOString()} label="Copy ISO" />
        {/if}
      </div>
    {:else}
      <div class="du-status du-err">✗ Not a UUID: it needs 32 hex digits (dashes optional).</div>
    {/if}
  {/if}
</div>

<style>
  .count {
    width: 70px;
    padding: 3px 6px;
  }
  .out {
    flex: none;
    height: 220px;
  }
  .inspect {
    margin-top: 8px;
  }
</style>
