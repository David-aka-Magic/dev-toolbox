<script lang="ts">
  import { parseTime, timeRows } from '$lib/devutils/time';
  import CopyButton from './CopyButton.svelte';

  let input = $state(String(Math.floor(Date.now() / 1000)));
  let now = $state(Date.now());
  // Tick for the clock and the "x minutes ago" line.
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  let parsed = $derived(parseTime(input, now));
  let rows = $derived(parsed && !isNaN(parsed.date.getTime()) ? timeRows(parsed.date, now) : null);

  // The date picker edits the same value (in local time).
  const pad = (n: number) => String(n).padStart(2, '0');
  let pickerValue = $derived(
    parsed && !isNaN(parsed.date.getTime())
      ? `${parsed.date.getFullYear()}-${pad(parsed.date.getMonth() + 1)}-${pad(parsed.date.getDate())}T${pad(parsed.date.getHours())}:${pad(parsed.date.getMinutes())}:${pad(parsed.date.getSeconds())}`
      : ''
  );

  function fromPicker(e: Event) {
    const v = (e.currentTarget as HTMLInputElement).value;
    if (v) input = String(Math.floor(new Date(v).getTime() / 1000));
  }
</script>

<div class="du-head">
  <h2>Timestamp</h2>
  <span class="du-note clock">Now: <span class="mono">{Math.floor(now / 1000)}</span> · {new Date(now).toLocaleTimeString()}</span>
  <CopyButton text={String(Math.floor(now / 1000))} label="Copy now" />
</div>

<div class="du-head">
  <input class="du-input grow" bind:value={input} placeholder="Unix time (s, ms, µs or ns), an ISO date, or “now”" spellcheck="false" />
  <button class="du-btn" onclick={() => (input = String(Math.floor(Date.now() / 1000)))}>Now</button>
  <input class="du-input picker" type="datetime-local" step="1" value={pickerValue} onchange={fromPicker} aria-label="Pick a date" />
</div>

{#if !input.trim()}
  <p class="du-note">Paste a timestamp or a date.</p>
{:else if !rows}
  <div class="du-status du-err">✗ Couldn't read that as a time. Try 1700000000, 1700000000000 or 2024-01-31T12:00:00Z.</div>
{:else}
  <div class="du-status">Read as <strong>{parsed?.from}</strong></div>
  <div class="du-rows">
    {#each rows as r (r.label)}
      <span class="k">{r.label}</span>
      <span class="v" title={r.value}>{r.value}</span>
      <CopyButton text={r.value} />
    {/each}
  </div>
{/if}

<style>
  .grow {
    flex: 1;
    min-width: 220px;
  }
  .picker {
    width: auto;
    font-family: inherit;
    color-scheme: dark light;
  }
  .clock .mono {
    font-family: 'Cascadia Mono', Consolas, monospace;
    color: var(--text-main);
  }
</style>
