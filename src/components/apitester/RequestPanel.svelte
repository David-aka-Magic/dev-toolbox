<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { apiStore } from '$lib/stores/apiStore';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { activeEnvironment, variableValues } from '$lib/stores/environmentStore';
  import { settings } from '$lib/stores/settingsStore';
  import { fillInUrl, hasVariables, prepareRequest } from '$lib/utils/apiVariables';
  import KeyValueEditor from './KeyValueEditor.svelte';
  import BodyEditor from './BodyEditor.svelte';

  let { onenvironments }: { onenvironments: () => void } = $props();

  /** Matches ApiResponse in src-tauri/src/api_request.rs */
  type ApiAnswer = { status: number; statusText: string; headers: [string, string][]; body: string; time: number; size: number };

  const CONTENT_TYPES: Record<string, string> = { json: 'application/json', form: 'application/x-www-form-urlencoded' };
  const HTTP_METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];

  let activeTab: 'params' | 'headers' | 'body' | 'auth' = $state('params');
  let isLoading = $state(false);

  let activeRequest = $derived($apiStore.activeRequest);

  /** Where the request goes, for an address with variables in it. */
  const preview = $derived.by(() => {
    const url = activeRequest?.url ?? '';
    if (!hasVariables(url)) return null;
    const missing = new Set<string>();
    return { url: fillInUrl(url, $variableValues, missing), missing: [...missing] };
  });

  function missingText(names: string[]): string {
    const list = names.map((name) => `{{${name}}}`).join(', ');
    return `${list} ${names.length === 1 ? 'has' : 'have'} no value in ${$activeEnvironment.name || 'this environment'}.`;
  }

  function updateMethod(e: Event) {
    const method = (e.target as HTMLSelectElement).value;
    apiStore.updateActiveRequest({ method });
  }

  function updateUrl(e: Event) {
    const url = (e.target as HTMLInputElement).value;
    apiStore.updateActiveRequest({ url });
  }

  async function sendRequest() {
    if (!activeRequest?.url || isLoading) return;

    const { url, headers, body: requestBody, missing } = prepareRequest(activeRequest, $variableValues);
    if (missing.length) {
      apiStore.setResponse({
        status: 0,
        statusText: 'Not sent',
        headers: {},
        body: `${missingText(missing)}\nGive it one under Environments, or pick another environment.`,
        time: 0,
        size: 0,
        error: true,
      }, false);
      return;
    }

    if (requestBody && !headers.some(([name]) => name.toLowerCase() === 'content-type')) {
      headers.push(['Content-Type', CONTENT_TYPES[activeRequest.bodyType] ?? 'text/plain']);
    }

    isLoading = true;

    try {
      const answer = await invoke<ApiAnswer>('send_api_request', {
        request: {
          method: activeRequest.method,
          url,
          headers,
          body: requestBody,
          followRedirects: $settings.apiFollowRedirects,
          timeoutMs: $settings.apiDefaultTimeout || 30000,
        },
      });

      const responseHeaders: Record<string, string> = {};
      for (const [name, value] of answer.headers) {
        // Cookies have commas in them, so each gets its own line.
        const before = responseHeaders[name];
        responseHeaders[name] = before === undefined ? value : before + (name === 'set-cookie' ? '\n' : ', ') + value;
      }

      let body = answer.body;
      if ($settings.apiAutoFormatJson && /[/+]json/i.test(responseHeaders['content-type'] ?? '')) {
        try {
          body = JSON.stringify(JSON.parse(body), null, 2);
        } catch {
          // It's empty, or not JSON after all.
        }
      }

      apiStore.setResponse({ ...answer, headers: responseHeaders, body }, $settings.apiSaveToHistory);
    } catch (err) {
      apiStore.setResponse({
        status: 0,
        statusText: 'Error',
        headers: {},
        body: String(err),
        time: 0,
        size: 0,
        error: true,
      }, false);
    } finally {
      isLoading = false;
    }
  }

  $effect(() =>
    registerToolCommands('api', [
      { id: 'api:send', title: 'Send the request', group: 'API Tester', keywords: 'run go', run: sendRequest },
    ]),
  );

  function getMethodColor(method: string): string {
    const colors: Record<string, string> = {
      GET: '#22c55e',
      POST: '#eab308',
      PUT: '#3b82f6',
      PATCH: '#a855f7',
      DELETE: '#ef4444',
      HEAD: '#06b6d4',
      OPTIONS: '#6b7280',
    };
    return colors[method] || '#6b7280';
  }

  function handleParamsUpdate(items: any[]) {
    apiStore.updateActiveRequest({ params: items });
  }

  function handleHeadersUpdate(items: any[]) {
    apiStore.updateActiveRequest({ headers: items });
  }

  function handleBodyUpdate(data: { body: string; bodyType: any }) {
    apiStore.updateActiveRequest({ body: data.body, bodyType: data.bodyType });
  }
</script>

<div class="request-panel">
  <div class="url-bar">
    <select 
      class="method-select" 
      value={activeRequest?.method || 'GET'}
      onchange={updateMethod}
      style="color: {getMethodColor(activeRequest?.method || 'GET')}"
    >
      {#each HTTP_METHODS as method}
        <option value={method} style="color: {getMethodColor(method)}">{method}</option>
      {/each}
    </select>

    <input 
      type="text" 
      class="url-input"
      placeholder="Enter request URL"
      value={activeRequest?.url || ''}
      oninput={updateUrl}
      onkeydown={(e) => e.key === 'Enter' && sendRequest()}
    />

    <button 
      class="send-btn" 
      onclick={sendRequest}
      disabled={isLoading || !activeRequest?.url}
    >
      {#if isLoading}
        <span class="spinner"></span>
      {:else}
        Send
      {/if}
    </button>
  </div>

  {#if preview}
    <div class="preview" class:missing={preview.missing.length > 0}>
      {#if preview.missing.length}
        <span>{missingText(preview.missing)}</span>
        <button onclick={onenvironments}>Set it</button>
      {:else}
        <span title={preview.url}>→ {preview.url}</span>
      {/if}
    </div>
  {/if}

  <div class="tabs">
    <button 
      class="tab" 
      class:active={activeTab === 'params'}
      onclick={() => activeTab = 'params'}
    >
      Params
      {#if activeRequest?.params?.filter(p => p.enabled && p.key).length}
        <span class="badge">{activeRequest.params.filter(p => p.enabled && p.key).length}</span>
      {/if}
    </button>
    <button 
      class="tab" 
      class:active={activeTab === 'headers'}
      onclick={() => activeTab = 'headers'}
    >
      Headers
      {#if activeRequest?.headers?.filter(h => h.enabled && h.key).length}
        <span class="badge">{activeRequest.headers.filter(h => h.enabled && h.key).length}</span>
      {/if}
    </button>
    <button 
      class="tab" 
      class:active={activeTab === 'body'}
      onclick={() => activeTab = 'body'}
    >
      Body
    </button>
    <button 
      class="tab" 
      class:active={activeTab === 'auth'}
      onclick={() => activeTab = 'auth'}
    >
      Auth
    </button>
  </div>

  <div class="tab-content">
    {#if activeTab === 'params'}
      <KeyValueEditor 
        items={activeRequest?.params || []}
        onupdate={handleParamsUpdate}
        placeholder={{ key: 'Parameter name', value: 'Value' }}
      />
    {:else if activeTab === 'headers'}
      <KeyValueEditor 
        items={activeRequest?.headers || []}
        onupdate={handleHeadersUpdate}
        placeholder={{ key: 'Header name', value: 'Value' }}
      />
    {:else if activeTab === 'body'}
      <BodyEditor 
        body={activeRequest?.body || ''}
        bodyType={activeRequest?.bodyType || 'json'}
        onupdate={handleBodyUpdate}
      />
    {:else if activeTab === 'auth'}
      <div class="auth-panel">
        <p class="placeholder-text">Authentication options coming soon</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .request-panel {
    display: flex;
    flex-direction: column;
    background: var(--bg-main);
  }

  .url-bar {
    display: flex;
    gap: 8px;
    padding: 12px;
    background: var(--bg-panel);
  }

  .method-select {
    width: 100px;
    padding: 8px 12px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    outline: none;
  }

  .method-select:focus {
    border-color: var(--border-focus);
  }

  .method-select option {
    background: var(--bg-panel);
    font-weight: 600;
  }

  .url-input {
    flex: 1;
    padding: 8px 12px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 13px;
    font-family: 'Fira Code', monospace;
    outline: none;
  }

  .url-input:focus {
    border-color: var(--border-focus);
  }

  .url-input::placeholder {
    color: var(--text-muted);
  }

  .send-btn {
    padding: 8px 24px;
    background: var(--border-focus);
    border: none;
    border-radius: 4px;
    color: var(--accent-text);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.15s;
    min-width: 80px;
  }

  .send-btn:hover:not(:disabled) {
    background: #2563eb;
  }

  .send-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .spinner {
    display: inline-block;
    width: 14px;
    height: 14px;
    border: 2px solid rgba(255,255,255,0.3);
    border-top-color: white;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .preview {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 12px 8px 120px;
    background: var(--bg-panel);
    color: var(--text-muted);
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
  }

  .preview span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .preview.missing {
    color: #eab308;
  }

  .preview button {
    flex: none;
    padding: 2px 8px;
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 12px;
    cursor: pointer;
  }

  .preview button:hover {
    background: var(--hover-bg);
  }

  .tabs {
    display: flex;
    gap: 4px;
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
  }

  .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 16px;
    background: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    color: var(--text-muted);
    font-size: 13px;
    cursor: pointer;
    transition: all 0.15s;
  }

  .tab:hover {
    color: var(--text-main);
  }

  .tab.active {
    color: var(--text-main);
    border-bottom-color: var(--border-focus);
  }

  .badge {
    padding: 2px 6px;
    background: var(--border-focus);
    border-radius: 10px;
    font-size: 10px;
    color: var(--accent-text);
  }

  .tab-content {
    padding: 12px;
    overflow: auto;
  }

  .auth-panel {
    padding: 24px;
    text-align: center;
  }

  .placeholder-text {
    color: var(--text-muted);
    font-size: 13px;
  }
</style>