<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { toStore } from 'svelte/store';
  import ConnectionModal from './ConnectionModal.svelte';
  import QueryHistory from './QueryHistory.svelte';
  import QueryTab from './QueryTab.svelte';
  import TableTab from './TableTab.svelte';
  import {
    connect, deleteConnection, disconnect, listDatabases, listTables, sqlConnections, sqlToOpen,
    type SqlConnection, type TableEntry,
  } from '$lib/stores/sqlStore';
  import { changesData, loadSqlHistory, sqlHistory, type SqlHistoryEntry } from '$lib/stores/sqlHistoryStore';
  import { registerToolCommands, type Command } from '$lib/stores/commandStore';
  import { currentView } from '$lib/stores/viewStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { activeProject, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';

  const HISTORY_KEY = 'sql-history-open';

  type Tab =
    | { id: string; type: 'query'; title: string; sql: string }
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
  let queryTabs = $state<Record<string, QueryTab | undefined>>({});
  let historyOpen = $state(localStorage.getItem(HISTORY_KEY) === 'yes');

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

  function newQuery(sql = '') {
    const id = crypto.randomUUID();
    queryCount += 1;
    tabs = [...tabs, { id, type: 'query', title: `Query ${queryCount}`, sql }];
    activeTab = id;
  }

  function toggleHistory() {
    historyOpen = !historyOpen;
    localStorage.setItem(HISTORY_KEY, historyOpen ? 'yes' : 'no');
  }

  /** Shows a query from the history: in a tab that has it already, the open one if it's empty, or a new one. */
  async function openFromHistory(entry: SqlHistoryEntry) {
    const queries = tabs.filter((tab) => tab.type === 'query');
    const same = queries.find((tab) => tab.sql.trim() === entry.sql);
    const empty = queries.find((tab) => tab.id === activeTab && !tab.sql.trim());
    if (same) activeTab = same.id;
    else if (empty) empty.sql = entry.sql;
    else newQuery(entry.sql);
    await tick();
    queryTabs[activeTab]?.focus();
  }

  async function runFromHistory(entry: SqlHistoryEntry) {
    const elsewhere = entry.database !== database;
    if (elsewhere || changesData(entry.sql)) {
      const sure = await confirmAction(
        (elsewhere ? `This was last run on "${entry.database}", and "${database}" is open now. Run it on "${database}"?` : `Run this on "${database}" again? It can change the database.`) +
          `\n\n${entry.sql.length > 400 ? `${entry.sql.slice(0, 400)}…` : entry.sql}`,
        { title: entry.name || 'Run query', confirm: 'Run', danger: changesData(entry.sql) },
      );
      if (!sure) return;
    }
    await openFromHistory(entry);
    queryTabs[activeTab]?.runAll();
  }

  /** Opens a session on `name`, closing any session there was. */
  async function openDatabase(target: SqlConnection, name: string) {
    const opened = await connect(target, name);
    if (sessionId) disconnect(sessionId);
    loadSqlHistory(target.id);
    connection = target;
    sessionId = opened;
    database = name;
    tabs = [];
    pendingTabs = new Set();
    queryCount = 0;
    tableSearch = '';
    newQuery();
    await tick();
    // Ready to type in, unless the cursor has gone somewhere else while this was connecting.
    const at = document.activeElement;
    if ($currentView === 'sql' && (!at || at === document.body || at.matches('[data-view]'))) {
      queryTabs[activeTab]?.focus();
    }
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

  async function switchDatabase(name: string) {
    if (!connection || name === database || !(await okToCloseTabs())) return;
    try {
      await openDatabase(connection, name);
    } catch (err) {
      sidebarError = String(err);
    }
  }

  async function onDatabasePicked(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    await switchDatabase(select.value);
    // Back to the one that's open, if that didn't work or wasn't wanted after all.
    select.value = database;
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

  // In a project, its connections come first.
  const isLinked = (c: SqlConnection) => $projectLinks.has('sql', c.id);
  const orderedConnections = $derived([...$sqlConnections.filter(isLinked), ...$sqlConnections.filter((c) => !isLinked(c))]);
  const linkedConnections = $derived($sqlConnections.filter(isLinked).length);

  async function removeConnection(target: SqlConnection) {
    loadSqlHistory(target.id);
    const hasHistory = !!$sqlHistory[target.id]?.length;
    const sure = await confirmAction(`Delete the connection "${target.name}"? This only removes it from this list${hasHistory ? ', along with its query history and favorites' : ''}. The database isn't touched.`, {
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

  // ---- Command palette ----------------------------------------------------------

  /** With the cursor in it when it's a query, so that it can be typed right away. */
  async function showTab(id: string) {
    activeTab = id;
    await tick();
    queryTabs[id]?.focus();
  }

  const favorites = $derived(((connection && $sqlHistory[connection.id]) ?? []).filter((entry) => entry.favoriteAt));

  const tablesToPick = toStore((): Command[] | string =>
    tables.length
      ? tables.map((entry) => ({
          id: `sql-table:${entry.schema}.${entry.name}`,
          title: entry.name,
          group: entry.schema,
          detail: entry.kind === 'table' ? entry.schema : `${entry.schema} (${entry.kind})`,
          run: () => openTable(entry),
        }))
      : 'This database has no tables yet.',
  );
  const favoritesToPick = toStore((): Command[] | string =>
    favorites.length
      ? favorites.map((entry) => ({
          id: `sql-favorite:${entry.id}`,
          title: entry.name || entry.sql.replace(/\s+/g, ' ').slice(0, 120),
          group: 'Favorites',
          detail: entry.database === database ? undefined : entry.database,
          keywords: entry.sql,
          run: () => runFromHistory(entry),
        }))
      : 'No favorites yet. Star a query in the history to run it from here.',
  );
  const databasesToPick = toStore((): Command[] =>
    databases.map((name) => ({
      id: `sql-database:${name}`,
      title: name,
      group: 'Databases',
      shortcut: name === database ? 'In use' : undefined,
      run: () => switchDatabase(name),
    })),
  );
  const tabsToPick = toStore((): Command[] | string =>
    tabs.length
      ? tabs.map((tab) => ({
          id: `sql-tab:${tab.id}`,
          title: tab.title,
          group: 'Tabs',
          shortcut: tab.id === activeTab ? 'In use' : undefined,
          run: () => showTab(tab.id),
        }))
      : 'No tabs are open.',
  );

  $effect(() =>
    registerToolCommands('sql', [
      { id: 'sql:new-connection', title: 'New Postgres connection', group: 'SQL', keywords: 'database add connect', anywhere: true, run: () => openModal(null) },
    ]),
  );

  const isConnected = $derived(!!sessionId);
  $effect(() => {
    if (!isConnected) return;
    return registerToolCommands('sql', [
      { id: 'sql:new-query', title: 'New query', group: 'SQL', keywords: 'tab', run: () => { newQuery(); return showTab(activeTab); } },
      { id: 'sql:run', title: 'Run everything in this query', group: 'SQL', keywords: 'execute go', run: () => queryTabs[activeTab]?.runAll() },
      { id: 'sql:favorite', title: 'Run a favorite query…', group: 'SQL', keywords: 'history saved star', next: () => ({ title: 'Run a favorite query', placeholder: 'Type part of its name or text', list: favoritesToPick }) },
      { id: 'sql:table', title: 'Open a table…', group: 'SQL', keywords: 'view rows data', next: () => ({ title: 'Open a table', placeholder: 'Which table?', list: tablesToPick }) },
      { id: 'sql:tabs', title: 'Go to a query or table that is open…', group: 'SQL', keywords: 'tab switch', next: () => ({ title: 'Go to a tab', placeholder: 'Which tab?', list: tabsToPick }) },
      { id: 'sql:database', title: 'Switch database…', group: 'SQL', keywords: 'use', next: () => ({ title: 'Switch database', placeholder: 'Which database?', list: databasesToPick }) },
      { id: 'sql:history', title: 'Show or hide the query history', group: 'SQL', keywords: 'favorites panel', run: toggleHistory },
      { id: 'sql:refresh', title: 'Refresh the table list', group: 'SQL', keywords: 'reload', run: loadSidebar },
      { id: 'sql:close-tab', title: 'Close tab', group: 'SQL', keywords: 'query table', run: () => closeTab(activeTab) },
      { id: 'sql:disconnect', title: 'Disconnect', group: 'SQL', keywords: 'connections leave', run: leave },
    ]);
  });
</script>

<ConnectionModal open={modalOpen} connection={editingConnection} onclose={() => (modalOpen = false)} />

{#if !sessionId || !connection}
  <div class="home">
    <div class="home-inner">
      <div class="home-head">
        <h2>Postgres connections</h2>
        <button class="primary" onclick={() => openModal(null)}>+ New connection</button>
      </div>
      {#each orderedConnections as item, i (item.id)}
        {@const linked = $projectLinks.has('sql', item.id)}
        {#if $activeProject && linkedConnections && i === 0}
          <h3 class="group">In {$activeProject.name}</h3>
        {:else if $activeProject && linkedConnections && i === linkedConnections}
          <h3 class="group">Other connections</h3>
        {/if}
        <div class="connection">
          <div class="details">
            <strong>{item.name}</strong>
            <span>{item.user}@{item.host}:{item.port}/{item.database}</span>
            {#if connectErrors[item.id]}<pre class="error" role="alert">{connectErrors[item.id]}</pre>{/if}
          </div>
          <button class="primary" onclick={() => connectTo(item)} disabled={connectingId !== null}>
            {connectingId === item.id ? 'Connecting...' : 'Connect'}
          </button>
          {#if $activeProject}
            <button
              class:linked
              onclick={() => toggleProjectLink('sql', item.id, item.name)}
              title={linked ? `Take it out of ${$activeProject.name}` : `Add it to ${$activeProject.name}, so it comes first while you're in it`}
            >{linked ? '✓ In project' : '+ Project'}</button>
          {/if}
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
        <select value={database} onchange={onDatabasePicked}>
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
        <button class="new-query" onclick={() => newQuery()} title="New query" aria-label="New query">+</button>
        <button class="history-toggle" class:on={historyOpen} aria-pressed={historyOpen} title="Queries run on this connection, and your favorites" onclick={toggleHistory}>History</button>
      </div>
      <div class="tab-body">
        {#each tabs as tab (tab.id)}
          <div class="tab-page" style:display={activeTab === tab.id ? 'block' : 'none'}>
            {#if tab.type === 'query'}
              <QueryTab bind:this={queryTabs[tab.id]} bind:sql={tab.sql} {sessionId} connectionId={connection.id} {database} />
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

    {#if historyOpen}
      <QueryHistory
        connectionId={connection.id}
        connectionName={connection.name}
        {database}
        onopen={openFromHistory}
        onrun={runFromHistory}
      />
    {/if}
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
  /* Stays in view however many tabs there are. */
  .history-toggle {
    position: sticky;
    right: 0;
    margin-left: auto;
    background: var(--bg-header);
    border: none;
    border-left: 1px solid var(--border);
    border-radius: 0;
    color: var(--text-muted);
  }
  .history-toggle:hover { color: var(--text-main); }
  .history-toggle.on { color: var(--border-focus); }
  .tab-body { flex: 1; min-height: 0; position: relative; }
  .tab-page { position: absolute; inset: 0; }
  .group {
    margin: 16px 0 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }
  .linked {
    border-color: var(--border-focus);
    color: var(--border-focus);
  }
</style>
