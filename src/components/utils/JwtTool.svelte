<script lang="ts">
  import { decodeJwt, timeClaims, validity, canVerify, verifyHmac } from '$lib/devutils/jwt';
  import { relative } from '$lib/devutils/time';
  import CopyButton from './CopyButton.svelte';

  let token = $state('');
  let secret = $state('');
  let secretIsBase64 = $state(false);
  let verified = $state<boolean | null>(null);
  let verifyError = $state<string | null>(null);
  // Re-check "expired" every few seconds while open.
  let now = $state(Date.now());

  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 5000);
    return () => clearInterval(t);
  });

  let decoded = $derived.by(() => {
    if (!token.trim()) return null;
    try {
      return { ok: true as const, jwt: decodeJwt(token) };
    } catch (e) {
      return { ok: false as const, error: e instanceof Error ? e.message : String(e) };
    }
  });

  let claims = $derived(decoded?.ok ? timeClaims(decoded.jwt.payload) : []);
  let status = $derived(decoded?.ok ? validity(decoded.jwt.payload, now) : null);
  let alg = $derived(decoded?.ok ? String(decoded.jwt.header.alg ?? '?') : '');

  $effect(() => {
    // Check the signature whenever the token or secret changes.
    const d = decoded;
    const s = secret;
    const b64 = secretIsBase64;
    verified = null;
    verifyError = null;
    if (!d?.ok || !s || !canVerify(d.jwt.header.alg)) return;
    let stale = false;
    verifyHmac(d.jwt, s, b64)
      .then((ok) => !stale && (verified = ok))
      .catch((e) => !stale && (verifyError = e instanceof Error ? e.message : String(e)));
    return () => (stale = true);
  });

  const pretty = (v: unknown) => JSON.stringify(v, null, 2);
</script>

<div class="du-head">
  <h2>JWT</h2>
  <span class="du-note">Decoded inside the app. The token isn't sent anywhere.</span>
</div>

<div class="du-pane">
  <div class="du-label">
    Token
    <span class="du-spacer"></span>
    {#if token}<button class="du-btn small" onclick={() => (token = '')}>Clear</button>{/if}
  </div>
  <textarea class="du-text wrap token" bind:value={token} placeholder="Paste a JWT (eyJ…), with or without “Bearer ”" spellcheck="false"></textarea>
</div>

{#if decoded && !decoded.ok}
  <div class="du-status du-err">✗ {decoded.error}</div>
{:else if decoded?.ok}
  <div class="du-head">
    {#if status}
      <span class="badge {status.state}">{status.message}</span>
    {/if}
    <span class="du-status">Algorithm <strong>{alg}</strong>{#if decoded.jwt.header.typ} · type {decoded.jwt.header.typ}{/if}</span>
  </div>

  {#if claims.length}
    <div class="du-rows">
      {#each claims as c (c.name)}
        <span class="k">{c.label} <code>{c.name}</code></span>
        <span class="v">{c.date.toLocaleString()} · {relative(c.date, now)}</span>
        <CopyButton text={c.date.toISOString()} label="Copy ISO" />
      {/each}
    </div>
  {/if}

  <div class="du-panes parts">
    <div class="du-pane">
      <div class="du-label">Header <span class="du-spacer"></span><CopyButton text={pretty(decoded.jwt.header)} /></div>
      <pre class="du-text json">{pretty(decoded.jwt.header)}</pre>
    </div>
    <div class="du-pane">
      <div class="du-label">Payload <span class="du-spacer"></span><CopyButton text={pretty(decoded.jwt.payload)} /></div>
      <pre class="du-text json">{pretty(decoded.jwt.payload)}</pre>
    </div>
  </div>

  <div>
    <div class="du-label">Signature</div>
    {#if canVerify(decoded.jwt.header.alg)}
      <div class="du-head">
        <input class="du-input secret" type="password" bind:value={secret} placeholder="Secret, to check the signature (optional)" autocomplete="off" />
        <label class="du-check"><input type="checkbox" bind:checked={secretIsBase64} /> Secret is Base64</label>
        {#if verified === true}<span class="du-ok">✓ Signature matches</span>{/if}
        {#if verified === false}<span class="du-err">✗ Signature doesn't match this secret</span>{/if}
        {#if verifyError}<span class="du-err">{verifyError}</span>{/if}
      </div>
    {:else}
      <p class="du-note">
        {alg === 'none' ? 'This token is unsigned (alg “none”): anyone could have made it.' : `${alg} signatures need the issuer's public key to check, which this tool doesn't do.`}
      </p>
    {/if}
  </div>
{/if}

<style>
  .token {
    flex: none;
    min-height: 90px;
    height: 90px;
  }
  .parts {
    flex: none;
  }
  .json {
    margin: 0;
    min-height: 0;
    max-height: 320px;
    overflow: auto;
    user-select: text;
  }
  code {
    font-size: 11px;
    color: var(--text-muted);
  }
  .badge {
    font-size: 12px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 10px;
    border: 1px solid currentColor;
  }
  .badge.valid {
    color: #3fb950;
  }
  .badge.expired {
    color: #f85149;
  }
  .badge.not-yet {
    color: #d29922;
  }
  .badge.no-expiry {
    color: var(--text-muted);
  }
  .secret {
    flex: 1;
    min-width: 200px;
  }
</style>
