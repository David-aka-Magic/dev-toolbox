<script lang="ts">
  import { untrack } from 'svelte';
  import Modal from '../ui/Modal.svelte';
  import Checkbox from '../ui/forms/Checkbox.svelte';
  import {
    forgetPassword, rememberForThisRun, saveConnection, savePassword, testConnection,
    type SqlConnection,
  } from '$lib/stores/sqlStore';

  let {
    open = false,
    connection = null,
    onclose,
  }: {
    open?: boolean;
    /** The connection to edit, or null to add one. */
    connection?: SqlConnection | null;
    onclose: () => void;
  } = $props();

  let name = $state('');
  let host = $state('localhost');
  let port = $state(5432);
  let database = $state('postgres');
  let user = $state('postgres');
  let password = $state('');
  let remember = $state(true);
  let requireSsl = $state(false);
  let testResult = $state<{ ok: boolean; text: string } | null>(null);
  let testing = $state(false);
  let error = $state('');

  $effect(() => {
    if (!open) return;
    untrack(() => {
      name = connection?.name ?? '';
      host = connection?.host ?? 'localhost';
      port = connection?.port ?? 5432;
      database = connection?.database ?? 'postgres';
      user = connection?.user ?? 'postgres';
      requireSsl = connection?.requireSsl ?? false;
      password = '';
      remember = true;
      testResult = null;
      error = '';
    });
  });

  // The id is needed before saving, so that a test can find an already saved password.
  function draft(): SqlConnection {
    return {
      id: connection?.id ?? crypto.randomUUID(),
      name: name.trim() || `${database} on ${host}`,
      host: host.trim(),
      port: Number(port),
      database: database.trim(),
      user: user.trim(),
      requireSsl,
    };
  }

  async function test() {
    testing = true;
    testResult = null;
    try {
      testResult = { ok: true, text: `Connected. Postgres ${await testConnection(draft(), password)}.` };
    } catch (e) {
      testResult = { ok: false, text: String(e) };
    } finally {
      testing = false;
    }
  }

  async function save(e: Event) {
    e.preventDefault();
    const saved = draft();
    error = '';
    try {
      // A blank password on an existing connection leaves things as they were.
      if (password) {
        if (remember) {
          await savePassword(saved.id, password);
          rememberForThisRun(saved.id, null);
        } else {
          await forgetPassword(saved.id);
          rememberForThisRun(saved.id, password);
        }
      }
      saveConnection(saved);
      onclose();
    } catch (err) {
      error = `The password couldn't be saved. ${err}`;
    }
  }
</script>

<Modal {open} title={connection ? 'Edit connection' : 'New connection'} width="440px" on:close={onclose}>
  <form onsubmit={save}>
    <label>Name
      <input bind:value={name} placeholder="Optional" />
    </label>
    <div class="row">
      <label class="grow">Host
        <input bind:value={host} required spellcheck="false" />
      </label>
      <label class="port">Port
        <input type="number" min="1" max="65535" bind:value={port} required />
      </label>
    </div>
    <label>Database
      <input bind:value={database} required spellcheck="false" />
    </label>
    <label>User
      <input bind:value={user} required spellcheck="false" />
    </label>
    <label>Password
      <input
        type="password"
        bind:value={password}
        autocomplete="off"
        placeholder={connection ? 'Leave blank to keep the current one' : ''}
      />
    </label>
    <div class="checks">
      <Checkbox label="Remember the password, in Windows Credential Manager" bind:checked={remember} />
      <Checkbox label="Require SSL" bind:checked={requireSsl} />
    </div>
    <p class="hint">For a database in Docker, use localhost and the port the container publishes, the part before the colon in <code>5433:5432</code>.</p>

    {#if testResult}
      <pre class="result" class:bad={!testResult.ok} role="status">{testResult.text}</pre>
    {/if}
    {#if error}<pre class="result bad" role="alert">{error}</pre>{/if}

    <div class="buttons">
      <button type="button" onclick={test} disabled={testing}>{testing ? 'Testing...' : 'Test'}</button>
      <span class="spacer"></span>
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="submit" class="primary">Save</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-muted); }
  .row { display: flex; gap: 10px; }
  .grow { flex: 1; }
  .port { width: 100px; }
  input:not([type='checkbox']) {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 8px;
    font-size: 13px;
    outline: none;
    width: 100%;
    box-sizing: border-box;
  }
  input:focus { border-color: var(--border-focus); }
  .checks { display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  .hint { margin: 0; font-size: 12px; color: var(--text-muted); }
  .result {
    margin: 0;
    padding: 8px 10px;
    border-radius: 4px;
    font-size: 12px;
    white-space: pre-wrap;
    background: rgba(34, 197, 94, 0.12);
    color: #4ade80;
  }
  .result.bad { background: rgba(239, 68, 68, 0.12); color: #f87171; }
  .buttons { display: flex; gap: 8px; }
  .spacer { flex: 1; }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 14px;
    font-size: 13px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
</style>
