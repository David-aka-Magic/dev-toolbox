<script lang="ts">
  import { untrack } from 'svelte';
  import ConnectionModal from './ConnectionModal.svelte';
  import QueryTab from './QueryTab.svelte';
  import TableTab from './TableTab.svelte';
  import {
    connect, deleteConnection, disconnect, listDatabases, listTables, sqlConnections, sqlToOpen,
    type SqlConnection, type TableEntry,
  } from '$lib/stores/sqlStore';
  import { confirmAction } from '$lib/utils/confirmDialog';

  type Tab =
    | { id: string; type: 'query'; title: string }
    | { id: string; type: 'table'; title: string; schema: string; table: string; kind: string };

  let modalOpen = $state(false);
  let editingConnection = $state<SqlConnection | null>(null);
  let connectingId = $state<string | null>(null);
  let connectErrors = $state<Record<string, string>>({});

  let connection = $state<SqlConnection | null>(null);
  let sessionId = $state<string | null>(null);
  let database = $state('');
  let databases = $state<string[]>([]);
  let tables = $state<TableEntry[]>([]);
  let tableSearch = $state('');
  let sidebarError = $state('');

  let tabs = $state<Tab[]>([]);
  let activeTab = $state('');
  let pendingTabs = $state<Set<string>>(new Set());
  let queryCount = 0;

  const schemas = $derived.by(() => {
    const search = tableSearch.trim().toLowerCase();
    const groups = new Map<string, TableEntry[]>();
    for (const table of tables) {
      if (search && !table.name.toLowerCase().includes(search)) continue;
      groups.set(table.schema, [...(groups.get(table.schema) ?? []), table]);
    }
    return [...groups];
  });

  function openModal(which: SqlConnection | null) {
    editingConnection = which;
    modalOpen = true;
  }

  async function loadSidebar() {
    if (!sessionId) return;
    sidebarError = '';
    try {
      [databases, tables] = await Promise.all([listDatabases(sessionId), listTables(sessionId)]);
    } catch (e) {
      sidebarError = String(e);
    }
  }

  function newQuery() {
    const id = crypto.randomUUID();
    queryCount += 1;
    tabs = [...tabs, { id, type: 'query', title: `Query ${queryCount}` }];
    activeTab = id;
  }

  /** Opens a session on `name`, closing any session there was. */
  async function openDatabase(target: SqlConnection, name: string) {
    const opened = await connect(target, name);
    if (sessionId) disconnect(sessionId);
    connection = target;
    sessionId = opened;
    database = name;
    tabs = [];
    pendingTabs = new Set();
    queryCount = 0;
    tableSearch = '';
    newQuery();
    await loadSidebar();
  }

  async function connectTo(target: SqlConnection) {
    connectingId = target.id;
    connectErrors = { ...connectErrors, [target.id]: '' };
    try {
      await openDatabase(target, target.database);
    } catch (e) {
      connectErrors = { ...connectErrors, [target.id]: String(e) };
    } finally {
      connectingId = null;
    }
  }

  async function okToCloseTabs(): Promise<boolean> {
    if (!pendingTabs.size) return true;
    return confirmAction("Some tables have changes that haven't been applied. Discard them?", {
      title: 'Unapplied changes',
      confirm: 'Discard',
      danger: true,
    });
  }

  async function switchDatabase(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const name = select.value;
    if (!connection || name === database) return;
    if (!(await okToCloseTabs())) {
      select.value = database;
      return;
    }
    try {
      await openDatabase(connection, name);
    } catch (err) {
      sidebarError = String(err);
      select.value = database;
    }
  }

  async function leave() {
    if (await okToCloseTabs()) closeSession();
  }

  function closeSession() {
    if (sessionId) disconnect(sessionId);
    connection = null;
    sessionId = null;
    tabs = [];
    tables = [];
    databases = [];
    pendingTabs = new Set();
  }

  $effect(() => {
    const target = $sqlToOpen;
    if (!target) return;
    untrack(() => {
      sqlToOpen.set(null);
      openFromElsewhere(target);
    });
  });

  async function openFromElsewhere(target: SqlConnection) {
    if (connectingId) return;
    if (sessionId && connection?.id === target.id) {
      // It's open already, unless the database was stopped in the meantime.
      await loadSidebar();
      if (!sidebarError) return;
    }
    if (sessionId && !(await okToCloseTabs())) return;
    // Shows the list of connections, where it says so if this doesn't work.
    closeSession();
    await connectTo(target);
  }

  async function removeConnection(target: SqlConnection) {
    const sure = await confirmAction(`Delete the connection "${target.name}"? This only removes it from this list. The database isn't touched.`, {
      title: 'Delete connection',
      confirm: 'Delete',
      danger: true,
    });
    if (sure) await deleteConnection(target.id);
  }

  function openTable(entry: TableEntry) {
    const id = `table:${entry.schema}.${entry.name}`;
    if (!tabs.some((t) => t.id === id)) {
      tabs = [...tabs, { id, type: 'table', title: entry.name, schema: entry.schema, table: entry.name, kind: entry.kind }];
    }
    activeTab = id;
  }

  async function closeTab(id: string) {
    if (pendingTabs.has(id)) {
      const sure = await confirmAction("This table has changes that haven't been applied. Discard them?", {
        title: 'Unapplied changes',
        confirm: 'Discard',
        danger: true,
      });
      if (!sure) return;
      setPending(id, false);
    }
    const index = tabs.findIndex((t) => t.id === id);
    tabs = tabs.filter((t) => t.id !== id);
    if (activeTab === id) activeTab = tabs[Math.min(index, tabs.length - 1)]?.id ?? '';
  }

  function setPending(id: string, pending: boolean) {
    if (pendingTabs.has(id) === pending) return;
    const next = new Set(pendingTabs);
    if (pending) next.add(id);
    else next.delete(id);
    pendingTabs = next;
  }
</script>

<ConnectionModal open={modalOpen} connection={editingConnection} onclose={() => (modalOpen = false)} />

{#if !sessionId || !connection}
  <div class="home">
    <div class="home-inner">
      <div class="home-head">
        <h2>Postgres connections</h2>
        <button class="primary" onclick={() => openModal(null)}>+ New connection</button>
      </div>
      {#each $sqlConnections as item (item.id)}
        <div class="connection">
          <div class="details">
            <strong>{item.name}</strong>
            <span>{item.user}@{item.host}:{item.port}/{item.database}</span>
            {#if connectErrors[item.id]}<pre class="error" role="alert">{connectErrors[item.id]}</pre>{/if}
          </div>
          <button class="primary" onclick={() => connectTo(item)} disabled={connectingId !== null}>
            {connectingId === item.id ? 'Connecting...' : 'Connect'}
          </button>
          <button onclick={() => openModal(item)}>Edit</button>
          <button onclick={() => removeConnection(item)}>Delete</button>
        </div>
      {:else}
        <p class="empty">No connections yet. Add one to browse and edit a Postgres database, like one running in Docker.</p>
      {/each}
    </div>
  </div>
{:else}
  <div class="workspace">
    <aside>
      <div class="side-head">
        <strong title="{connection.user}@{connection.host}:{connection.port}">{connection.name}</strong>
        <button onclick={leave}>Disconnect</button>
      </div>
      <label class="db-picker">Database
        <select value={database} onchange={switchDatabase}>
          {#each databases as name}<option value={name}>{name}</option>{/each}
        </select>
      </label>
      <div class="side-actions">
        <input placeholder="Find a table" bind:value={tableSearch} spellcheck="false" />
        <button onclick={loadSidebar} title="Refresh the table list" aria-label="Refresh the table list">↻</button>
      </div>
      {#if sidebarError}<pre class="error" role="alert">{sidebarError}</pre>{/if}
      <div class="table-list">
        {#each schemas as [schema, entries]}
          <div class="schema">{schema}</div>
          {#each entries as entry}
            <button
              class="table-item"
              class:active={activeTab === `table:${entry.schema}.${entry.name}`}
              title={entry.kind === 'table' ? entry.name : `${entry.name} (${entry.kind})`}
              onclick={() => openTable(entry)}
            >
              <span class="name">{entry.name}</span>
              {#if entry.kind !== 'table'}<span class="kind">{entry.kind}</span>{/if}
            </button>
          {/each}
        {:else}
          <p class="empty small">{tables.length ? 'No tables match.' : 'This database has no tables yet.'}</p>
        {/each}
      </div>
    </aside>

    <main>
      <div class="tabs" role="tablist">
        {#each tabs as tab (tab.id)}
          <div class="tab" class:active={activeTab === tab.id}>
            <button role="tab" aria-selected={activeTab === tab.id} class="tab-name" onclick={() => (activeTab = tab.id)}>
              {tab.title}{pendingTabs.has(tab.id) ? ' •' : ''}
            </button>
            <button class="tab-close" aria-label="Close {tab.title}" title="Close" onclick={() => closeTab(tab.id)}>×</button>
          </div>
        {/each}
        <button class="new-query" onclick={newQuery} title="New query" aria-label="New query">+</button>
      </div>
      <div class="tab-body">
        {#each tabs as tab (tab.id)}
          <div class="tab-page" style:display={activeTab === tab.id ? 'block' : 'none'}>
            {#if tab.type === 'query'}
              <QueryTab {sessionId} />
            {:else}
              <TableTab
                {sessionId}
                schema={tab.schema}
                table={tab.table}
                kind={tab.kind}
                onpendingchange={(pending) => setPending(tab.id, pending)}
              />
            {/if}
          </div>
        {/each}
        {#if !tabs.length}
          <p class="empty">Pick a table on the left, or open a new query with +.</p>
        {/if}
      </div>
    </main>
  </div>
{/if}

<style>
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: var(--border-focus); }
  button:disabled { opacity: 0.5; cursor: default; }
  .primary { background: var(--border-focus); border-color: var(--border-focus); color: var(--accent-text); }
  .empty { color: var(--text-muted); font-size: 13px; padding: 20px; margin: 0; user-select: none; }
  .empty.small { padding: 10px 12px; font-size: 12px; }
  .error {
    margin: 4px 0 0;
    padding: 6px 8px;
    color: #f87171;
    font-size: 12px;
    white-space: pre-wrap;
    user-select: text;
  }

  .home { height: 100%; overflow: auto; }
  .home-inner { max-width: 720px; margin: 0 auto; padding: 32px 24px; }
  .home-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }
  h2 { margin: 0; font-size: 18px; font-weight: 600; user-select: none; }
  .connection {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 14px;
    margin-bottom: 8px;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .details { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .details span { color: var(--text-muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .workspace { display: flex; height: 100%; }
  aside {
    flex: 0 0 240px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px;
    box-sizing: border-box;
    background: var(--bg-panel);
    border-right: 1px solid var(--border);
    min-height: 0;
  }
  .side-head { display: flex; align-items: center; gap: 8px; font-size: 13px; user-select: none; }
  .side-head strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .side-head button { padding: 3px 8px; }
  .db-picker { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-muted); user-select: none; }
  select, .side-actions input {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 7px;
    font-size: 12px;
    outline: none;
    min-width: 0;
  }
  select:focus, .side-actions input:focus { border-color: var(--border-focus); }
  .side-actions { display: flex; gap: 6px; }
  .side-actions input { flex: 1; }
  .side-actions button { padding: 3px 8px; }
  .table-list { flex: 1; min-height: 0; overflow-y: auto; margin: 0 -10px -10px; padding-bottom: 10px; }
  .schema {
    padding: 8px 12px 4px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    user-select: none;
  }
  .table-item {
    display: flex;
    align-items: baseline;
    gap: 6px;
    width: 100%;
    padding: 4px 12px 4px 18px;
    background: none;
    border: none;
    border-radius: 0;
    text-align: left;
    font-size: 13px;
  }
  .table-item:hover { background: var(--hover-bg); }
  .table-item.active { background: var(--selection); }
  .table-item .name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .table-item .kind { flex: none; font-size: 10px; color: var(--text-muted); }

  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .tabs {
    display: flex;
    align-items: stretch;
    overflow-x: auto;
    flex: none;
    background: var(--bg-header);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  .tabs::-webkit-scrollbar { height: 3px; }
  .tab { display: flex; align-items: center; border-right: 1px solid var(--border); flex: none; }
  .tab.active { background: var(--tab-active-bg); box-shadow: inset 0 -2px 0 var(--tab-active-border); }
  .tab button { background: none; border: none; border-radius: 0; }
  .tab-name { color: var(--tab-inactive-fg); padding: 8px 4px 8px 12px; }
  .tab.active .tab-name { color: var(--tab-active-fg); }
  .tab-close { color: var(--text-muted); padding: 2px 8px; font-size: 14px; }
  .tab-close:hover { color: var(--text-main); }
  .new-query { background: none; border: none; color: var(--text-muted); font-size: 16px; padding: 0 12px; }
  .new-query:hover { color: var(--text-main); }
  .tab-body { flex: 1; min-height: 0; position: relative; }
  .tab-page { position: absolute; inset: 0; }
</style>
