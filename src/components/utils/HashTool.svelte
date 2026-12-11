<script lang="ts">
  import { ALGORITHMS, digest, hmac, toHex, type Algorithm } from '$lib/devutils/hash';
  import { bytesToBase64 } from '$lib/devutils/encode';
  import CopyButton from './CopyButton.svelte';

  let source = $state<'text' | 'file'>('text');
  let text = $state('');
  let file = $state<{ name: string; bytes: Uint8Array } | null>(null);
  let loadingFile = $state(false);
  let key = $state('');
  let upper = $state(false);
  let asBase64 = $state(false);
  let expected = $state('');
  let results = $state<{ alg: Algorithm; bytes: Uint8Array | null }[]>([]);
  let error = $state<string | null>(null);

  const MAX_FILE = 1024 * 1024 * 1024; // the whole file is read into memory

  async function pickFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    input.value = '';
    if (!f) return;
    if (f.size > MAX_FILE) {
      error = 'Files over 1 GB are too big to hash here.';
      return;
    }
    error = null;
    loadingFile = true;
    try {
      file = { name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) };
      source = 'file';
    } finally {
      loadingFile = false;
    }
  }

  // Recompute every hash when the input or key changes.
  $effect(() => {
    const data = source === 'text' ? new TextEncoder().encode(text) : file?.bytes;
    const k = key;
    if (!data || (source === 'text' && !text)) {
      results = [];
      return;
    }
    let stale = false;
    Promise.all(
      ALGORITHMS.map(async (alg) => ({
        alg,
        // There's no HMAC-MD5 in Web Crypto; with a key MD5 is left out.
        bytes: k ? (alg === 'MD5' ? null : await hmac(alg, k, data)) : await digest(alg, data),
      }))
    )
      .then((r) => !stale && (results = r))
      .catch((e) => !stale && (error = String(e)));
    return () => (stale = true);
  });

  const show = (b: Uint8Array) => (asBase64 ? bytesToBase64(b) : toHex(b, upper));
  let want = $derived(expected.trim().replace(/\s+/g, ''));
  let matchAlg = $derived(
    want ? (results.find((r) => r.bytes && (toHex(r.bytes) === want.toLowerCase() || bytesToBase64(r.bytes) === want))?.alg ?? null) : null
  );
</script>

<div class="du-head">
  <h2>Hash</h2>
  <div class="du-seg">
    <button class:on={source === 'text'} onclick={() => (source = 'text')}>Text</button>
    <button class:on={source === 'file'} onclick={() => (source = 'file')} disabled={!file}>File</button>
  </div>
  <label class="du-btn">
    {loadingFile ? 'Reading…' : 'Choose file…'}
    <input type="file" hidden onchange={pickFile} />
  </label>
  {#if file}<span class="du-note" title={file.name}>{file.name} · {file.bytes.length.toLocaleString()} bytes</span>{/if}
  <span class="du-spacer"></span>
  <label class="du-check"><input type="checkbox" bind:checked={asBase64} /> Base64</label>
  {#if !asBase64}<label class="du-check"><input type="checkbox" bind:checked={upper} /> Uppercase</label>{/if}
</div>

{#if source === 'text'}
  <textarea class="du-text wrap input" bind:value={text} placeholder="Text to hash (as UTF-8)" spellcheck="false"></textarea>
{/if}

<div class="du-head">
  <input class="du-input grow" bind:value={key} placeholder="HMAC key (optional): signs instead of plain hashing" autocomplete="off" spellcheck="false" />
</div>

{#if error}<div class="du-status du-err">✗ {error}</div>{/if}

{#if results.length}
  <div class="du-rows hashes">
    {#each results as r (r.alg)}
      <span class="k">{key && r.alg !== 'MD5' ? 'HMAC-' : ''}{r.alg}</span>
      <span class="v" class:match={matchAlg === r.alg} title={r.bytes ? show(r.bytes) : ''}>
        {r.bytes ? show(r.bytes) : '— (no HMAC-MD5)'}
      </span>
      <CopyButton text={r.bytes ? show(r.bytes) : ''} />
    {/each}
  </div>
{:else}
  <p class="du-note">{source === 'text' ? 'Type something to see its hashes.' : 'Choose a file to hash.'}</p>
{/if}

<div>
  <div class="du-label">Compare</div>
  <input class="du-input" bind:value={expected} placeholder="Paste an expected checksum to check it against these" spellcheck="false" />
  {#if want && results.length}
    {#if matchAlg}
      <div class="du-status du-ok">✓ Matches {matchAlg}</div>
    {:else}
      <div class="du-status du-err">✗ Doesn't match any of these</div>
    {/if}
  {/if}
</div>

<p class="du-note">MD5 and SHA-1 are fine for checksums but broken for security; use SHA-256 or higher for anything that matters.</p>

<style>
  .input {
    flex: none;
    height: 140px;
  }
  .grow {
    flex: 1;
  }
  .hashes .v {
    white-space: normal;
    word-break: break-all;
  }
  .match {
    color: #3fb950;
    font-weight: 600;
  }
  label.du-btn {
    display: inline-flex;
    align-items: center;
  }
</style>
