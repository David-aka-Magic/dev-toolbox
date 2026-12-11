<script lang="ts">
  import RequestPanel from './RequestPanel.svelte';
  import ResponsePanel from './ResponsePanel.svelte';
  import CollectionsSidebar from './CollectionsSideBar.svelte';
  import EnvironmentsModal from './EnvironmentsModal.svelte';
  import { apiStore } from '$lib/stores/apiStore';
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { activeEnvironment, environments } from '$lib/stores/environmentStore';

  let showSidebar = $state(true);
  let showEnvironments = $state(false);

  function toggleSidebar() {
    showSidebar = !showSidebar;
  }

  $effect(() =>
    registerToolCommands('api', [
      { id: 'api:environments', title: 'Edit API environments', group: 'API Tester', keywords: 'variables', anywhere: true, run: () => { showEnvironments = true; } },
      { id: 'api:sidebar', title: 'Show or hide collections', group: 'API Tester', keywords: 'side bar saved history', run: toggleSidebar },
    ]),
  );

  function handleNewRequest() {
    apiStore.createNewRequest();
  }
</script>

<div class="api-tester">
  {#if showSidebar}
    <div class="sidebar">
      <CollectionsSidebar ontoggle={toggleSidebar} />
    </div>
  {/if}

  <div class="main-content">
    <div class="toolbar">
      {#if !showSidebar}
        <button class="toolbar-btn" onclick={toggleSidebar} title="Show Collections">
          <span class="icon">☰</span>
        </button>
      {/if}
      <button class="toolbar-btn new-btn" onclick={handleNewRequest}>
        <span class="icon">+</span>
        <span>New Request</span>
      </button>

      <div class="environment">
        <select
          aria-label="Environment"
          title="Where requests are sent, and which values {'{{variables}}'} get"
          value={$activeEnvironment.id}
          onchange={(e) => environments.use(e.currentTarget.value)}
        >
          {#each $environments.environments as { id, name } (id)}
            <option value={id}>{name || 'Unnamed'}</option>
          {/each}
        </select>
        <button class="toolbar-btn" onclick={() => (showEnvironments = true)}>Environments</button>
      </div>
    </div>

    <div class="panels-container">
      <div class="request-section">
        <RequestPanel onenvironments={() => (showEnvironments = true)} />
      </div>
      <div class="response-section">
        <ResponsePanel />
      </div>
    </div>
  </div>
</div>

{#if showEnvironments}
  <EnvironmentsModal onclose={() => (showEnvironments = false)} />
{/if}

<style>
  .api-tester {
    display: flex;
    height: 100%;
    width: 100%;
    background: var(--bg-main);
    color: var(--text-main);
  }

  .sidebar {
    width: 280px;
    flex-shrink: 0;
    border-right: 1px solid var(--border);
    background: var(--bg-panel);
  }

  .main-content {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
  }

  .toolbar-btn {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    cursor: pointer;
    font-size: 13px;
    transition: all 0.15s;
  }

  .toolbar-btn:hover {
    background: var(--hover-bg);
    border-color: var(--border-focus);
  }

  .new-btn {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }

  .new-btn:hover {
    background: #2563eb;
  }

  .environment {
    display: flex;
    gap: 8px;
    margin-left: auto;
  }

  .environment select {
    max-width: 180px;
    padding: 6px 10px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
    color: var(--text-main);
    font-size: 13px;
    cursor: pointer;
    outline: none;
  }

  .environment select:focus {
    border-color: var(--border-focus);
  }

  .environment option {
    background: var(--bg-panel);
  }

  .icon {
    font-size: 14px;
  }

  .panels-container {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }

  .request-section {
    flex: 0 0 auto;
    max-height: 50%;
    overflow: auto;
    border-bottom: 1px solid var(--border);
  }

  .response-section {
    flex: 1;
    min-height: 200px;
    overflow: hidden;
  }
</style>