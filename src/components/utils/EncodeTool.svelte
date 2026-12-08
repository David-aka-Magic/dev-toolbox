<script lang="ts">
  import { base64Encode, base64Decode, bytesToBase64, urlEncode, urlDecode, parseQuery } from '$lib/devutils/encode';
  import { toHex } from '$lib/devutils/hash';
  import CopyButton from './CopyButton.svelte';
  import { untrack } from 'svelte';

  /**
   * Two boxes that stay in sync: type plain text on the left to encode, or
   * paste encoded text on the right to decode.
   */
  let mode = $state<'base64' | 'url'>((localStorage.getItem('devutils-encode-mode') as 'base64' | 'url') || 'base64');
  let plain = $state('');
  let encoded = $state('');
  let error = $state<string | null>(null);
  let binary = $state<Uint8Array | null>(null);
  /** Which side was typed in last; the other side follows it. */
  let source = $state<'plain' | 'encoded'>('plain');

  let urlSafe = $state(false);
  let urlComponent = $state(true);
  let plusAsSpace = $state(true);
  let dataUri = $state(false);
  let fileInfo = $state<string | null>(null);

  $effect(() => localStorage.setItem('devutils-encode-mode', mode));

  // Re-run when an option changes, from whichever side was edited last.
  // (Typing is handled by onPlain/onEncoded; untrack keeps this to the options.)
  $effect(() => {
    void mode, urlSafe, urlComponent, plusAsSpace;
    untrack(() => {
      if (source === 'plain') encodeNow();
      else if (!fileInfo) decodeNow();
    });
  });

  function encodeNow() {
    error = null;
    binary = null;
    try {
      encoded = mode === 'base64' ? base64Encode(plain, urlSafe) : urlEncode(plain, urlComponent);
    } catch (e) {
      error = String(e instanceof Error ? e.message : e);
    }
  }

  function decodeNow() {
    error = null;
    binary = null;
    fileInfo = null;
    if (!encoded.trim()) {
      plain = '';
      return;
    }
    try {
      if (mode === 'base64') {
        const raw = encoded.trim().replace(/^data:[^,]*;base64,/, '');
        const r = base64Decode(raw);
        plain = r.text;
        if (r.binary) binary = r.bytes;
      } else {
        plain = urlDecode(encoded, plusAsSpace);
      }
    } catch (e) {
      error = mode === 'url' ? 'Not valid URL encoding: a “%” must be followed by two hex digits.' : String(e instanceof Error ? e.message : e);
    }
  }

  function onPlain() {
    source = 'plain';
    fileInfo = null;
    encodeNow();
  }

  function onEncoded() {
    source = 'encoded';
    decodeNow();
  }

  async function encodeFile(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    (e.currentTarget as HTMLInputElement).value = '';
    if (!file) return;
    if (file.size > 50 * 1024 * 1024) {
      error = 'That file is over 50 MB; Base64 of it would be too big to show here.';
      return;
    }
    const bytes = new Uint8Array(await file.arrayBuffer());
    const b64 = bytesToBase64(bytes, urlSafe);
    source = 'encoded';
    error = null;
    binary = bytes;
    plain = '';
    encoded = dataUri ? `data:${file.type || 'application/octet-stream'};base64,${b64}` : b64;
    fileInfo = `${file.name} · ${bytes.length.toLocaleString()} bytes`;
  }

  function swap() {
    const p = plain;
    plain = encoded;
    encoded = p;
    source = 'plain';
    encodeNow();
  }

  let query = $derived(mode === 'url' ? parseQuery(source === 'encoded' ? encoded : plain) : null);
  let hexPreview = $derived(binary ? toHex(binary.subarray(0, 256)).replace(/(..)/g, '$1 ').trim() : '');
</script>

<div class="du-head">
  <h2>Encode / Decode</h2>
  <div class="du-seg">
    <button class:on={mode === 'base64'} onclick={() => (mode = 'base64')}>Base64</button>
    <button class:on={mode === 'url'} onclick={() => (mode = 'url')}>URL</button>
  </div>
  {#if mode === 'base64'}
    <label class="du-check" title="Use - and _ instead of + and /, without = padding (as in JWTs and URLs)">
      <input type="checkbox" bind:checked={urlSafe} /> URL-safe
    </label>
    <span class="du-spacer"></span>
    <label class="du-check"><input type="checkbox" bind:checked={dataUri} /> As data: URI</label>
    <label class="du-btn">
      Encode a file…
      <input type="file" hidden onchange={encodeFile} />
    </label>
  {:else}
    <label class="du-check" title="On: encode everything (for one query value). Off: keep : / ? # & = so a whole URL stays a URL.">
      <input type="checkbox" bind:checked={urlComponent} /> Encode / ? &amp; = too
    </label>
    <label class="du-check" title="Form-encoded query strings use + for spaces">
      <input type="checkbox" bind:checked={plusAsSpace} /> Decode + as space
    </label>
  {/if}
</div>

<div class="du-panes">
  <div class="du-pane">
    <div class="du-label">
      Text
      <span class="du-spacer"></span>
      <button class="du-btn small" onclick={swap} title="Swap the two sides">⇄ Swap</button>
      <CopyButton text={plain} />
    </div>
    {#if binary && source === 'encoded'}
      <div class="du-text wrap binary">
        <div class="du-warn">Binary data{fileInfo ? ` (${fileInfo})` : ''}, not text. First {Math.min(256, binary.length)} bytes:</div>
        <div class="hex">{hexPreview}</div>
      </div>
    {:else}
      <textarea class="du-text wrap" bind:value={plain} oninput={onPlain} placeholder="Type text to encode" spellcheck="false"></textarea>
    {/if}
  </div>
  <div class="du-pane">
    <div class="du-label">
      {mode === 'base64' ? 'Base64' : 'URL-encoded'}
      <span class="du-spacer"></span>
      {#if encoded}<span class="du-note">{encoded.length.toLocaleString()} chars</span>{/if}
      <CopyButton text={encoded} />
    </div>
    <textarea class="du-text wrap" bind:value={encoded} oninput={onEncoded} placeholder="…or paste encoded text to decode" spellcheck="false"></textarea>
  </div>
</div>

{#if error}
  <div class="du-status du-err">✗ {error}</div>
{/if}

{#if query && query.length}
  <div>
    <div class="du-label">Query parameters</div>
    <div class="du-rows">
      {#each query as [k, v], i (i)}
        <span class="k">{k}</span>
        <span class="v" title={v}>{v}</span>
        <CopyButton text={v} />
      {/each}
    </div>
  </div>
{/if}

<style>
  .binary {
    overflow: auto;
  }
  .hex {
    margin-top: 6px;
    color: var(--text-muted);
    word-spacing: 2px;
  }
  label.du-btn {
    display: inline-flex;
    align-items: center;
  }
</style>
