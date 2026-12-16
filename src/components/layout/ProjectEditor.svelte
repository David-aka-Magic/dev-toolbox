<script lang="ts">
  import { untrack } from 'svelte';
  import Modal from '../ui/Modal.svelte';
  import {
    activeProject,
    deleteProject,
    linkToProject,
    linksOf,
    projects,
    renameProject,
    setMainLink,
    unlinkFromProject,
  } from '$lib/stores/projectStore';
  import {
    locateFolder,
    mainFolderChanged,
    pickFolder,
    projectEditor,
    startNewProject,
    switchProject,
    useSharedPath,
  } from '$lib/projects/switchProject';
  import type { ProjectLink } from '$lib/stores/projectStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { isSamePath } from '../filesystem/hooks/fileUtils';
  import { linkSections, readLinkables, type LinkSection as Section } from '$lib/projects/projectItems';
  import { shareProject, sharedProjects, teamStatus } from '$lib/stores/teamServerStore';

  const wanted = $derived($projectEditor);
  const editing = $derived(wanted?.mode === 'edit' ? ($projects.find((p) => p.id === wanted.id) ?? null) : null);

  // A new project's name and folders, until it's made.
  let name = $state('');
  let newFolders = $state<string[]>([]);
  let error = $state('');
  let busy = $state(false);

  // Fresh each time the window opens, but not each time the project is saved.
  $effect(() => {
    if (!wanted) return;
    untrack(() => {
      name = editing?.name ?? '';
      newFolders = [];
      error = '';
    });
  });

  const folders = $derived(
    editing
      ? linksOf(editing, 'folder').map((l) => ({ path: l.target, main: l.main, id: l.id, link: l as ProjectLink | null }))
      : newFolders.map((path, i) => ({ path, main: i === 0, id: path, link: null as ProjectLink | null })),
  );

  const close = () => projectEditor.set(null);

  // ── Links to the other tools ────────────────────────────────────────────
  // What there is to link, read fresh when the window opens for a project.
  $effect(() => {
    if (wanted?.mode === 'edit') readLinkables();
  });

  const sections = $derived($linkSections);

  /** A link's name now, or what it was called when it was linked if it's gone. */
  function linkName(section: Section, target: string, label: string) {
    return section.options.find((o) => o.target === target)?.name ?? (label || target);
  }

  const isGone = (section: Section, target: string) =>
    section.known && !section.options.some((o) => o.target === target);

  async function addLink(section: Section, select: HTMLSelectElement) {
    const option = section.options.find((o) => o.target === select.value);
    select.value = '';
    if (!editing || !option) return;
    await run(() => linkToProject(editing.id, section.kind, option.target, option.name));
  }

  async function addFolder() {
    const folder = await pickFolder();
    if (!folder) return;
    if (folders.some((f) => isSamePath(f.path, folder))) return;
    if (editing) {
      const hadMain = folders.length > 0;
      await run(() => linkToProject(editing.id, 'folder', folder));
      if (!hadMain) await followMain();
    } else {
      newFolders = [...newFolders, folder];
    }
  }

  async function removeFolder(folder: { id: string; main: boolean }) {
    if (editing) {
      await run(() => unlinkFromProject(folder.id));
      if (folder.main) await followMain();
    } else {
      newFolders = newFolders.filter((f) => f !== folder.id);
    }
  }

  async function makeMain(folder: { id: string; path: string }) {
    if (editing) {
      await run(() => setMainLink(folder.id));
      await followMain();
    } else {
      newFolders = [folder.path, ...newFolders.filter((f) => f !== folder.path)];
    }
  }

  /** The tools move to the new main folder, if this is the project they're in. */
  async function followMain() {
    if (editing && $activeProject?.id === editing.id) await mainFolderChanged();
  }

  async function saveName() {
    if (!editing) return;
    const clean = name.trim();
    if (!clean) {
      name = editing.name;
      return;
    }
    if (clean !== editing.name) await run(() => renameProject(editing.id, clean));
  }

  async function create() {
    if (!name.trim()) {
      error = 'Give the project a name.';
      return;
    }
    busy = true;
    try {
      const id = await startNewProject(name.trim(), newFolders);
      // Stays open on the new project, for linking the rest.
      projectEditor.set({ mode: 'edit', id });
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  // ── Sharing on the team server ──────────────────────────────────────────
  const shared = $derived(editing ? $sharedProjects.find((p) => p.id === editing.id) : undefined);

  async function share() {
    if (!editing) return;
    const project = editing;
    const charts = linksOf(project, 'gantt').length;
    const what = charts ? `It and its ${charts === 1 ? 'Gantt chart' : `${charts} Gantt charts`}` : 'It';
    const yes = await confirmAction(
      `Share "${project.name}" on the team server? ${what} will sync with everyone you invite to it. Its other links go along as links: the folders, notes and the rest stay on this computer.`,
      { confirm: 'Share' },
    );
    if (!yes) return;
    busy = true;
    await run(() => shareProject(project.id));
    busy = false;
  }

  async function remove() {
    if (!editing) return;
    const project = editing;
    const yes = await confirmAction(
      `Delete the project "${project.name}"? Only the project and its links go: the folders and everything else it links to stay as they are.` +
        (shared ? ' It\'s shared, so it goes for everyone in it too.' : ''),
      { confirm: 'Delete', danger: true },
    );
    if (!yes) return;
    if ($activeProject?.id === project.id) await switchProject(null);
    await run(() => deleteProject(project.id));
    close();
  }

  async function run(work: () => Promise<unknown>) {
    error = '';
    try {
      await work();
    } catch (e) {
      error = String(e);
    }
  }
</script>

{#if wanted && (wanted.mode === 'new' || editing)}
  <Modal open title={editing ? 'Project' : 'New project'} width="520px" on:close={close}>
    <div class="editor">
      <label class="field">
        <span>Name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          bind:value={name}
          autofocus
          placeholder="Like Dev Toolkit or Website redesign"
          onblur={saveName}
          onkeydown={(e) => {
            if (e.key === 'Enter') editing ? (e.currentTarget as HTMLInputElement).blur() : create();
          }}
        />
      </label>

      <section>
        <h3>Folders</h3>
        <p class="hint">
          The folders stay where they are; the project only links to them. The main one is where the terminal, File Manager,
          Editor and Git start. When a folder is somewhere else on this computer than on your others, choose where it is here;
          that stays on this computer.
        </p>
        <ul class="folders">
          {#each folders as folder (folder.id)}
            <li>
              <label class="main" title="Main folder">
                <input type="radio" name="main-folder" checked={folder.main} onchange={() => makeMain(folder)} />
                <span class="sr-only">Make it the main folder</span>
              </label>
              <div class="where">
                <span class="path" class:gone={folder.link?.missing} title={folder.path}>{folder.path}</span>
                {#if folder.link?.missing}
                  <span class="note missing">
                    Not on this computer.
                    <button class="link" onclick={() => run(() => locateFolder(folder.link!))}>Choose where it is…</button>
                  </span>
                {:else if folder.link?.shared_target}
                  <span class="note" title={folder.link.shared_target}>
                    Here only. Elsewhere: {folder.link.shared_target}
                  </span>
                {/if}
                {#if folder.link?.shared_target}
                  <span class="note">
                    {#if !folder.link.missing}
                      <button class="link" onclick={() => run(() => locateFolder(folder.link!))}>Choose another…</button>
                      ·
                    {/if}
                    <button class="link" onclick={() => run(() => useSharedPath(folder.link!))}>Use the shared path</button>
                  </span>
                {/if}
              </div>
              {#if folder.main}<span class="badge">Main</span>{/if}
              <button class="remove" onclick={() => removeFolder(folder)} aria-label="Unlink {folder.path}" title="Unlink">×</button>
            </li>
          {:else}
            <li class="none">No folders yet. A project doesn't need one.</li>
          {/each}
        </ul>
        <button onclick={addFolder}>Link a folder…</button>
      </section>

      {#if editing}
        {@const project = editing}
        {#each sections as section (section.kind)}
          {@const linked = linksOf(project, section.kind)}
          {@const free = section.options.filter((o) => !linked.some((l) => l.target === o.target))}
          <section>
            <h3>{section.title}</h3>
            {#if linked.length}
              <ul class="folders">
                {#each linked as link (link.id)}
                  {@const gone = isGone(section, link.target)}
                  <li>
                    <span class="path" class:gone title={gone ? "It's not there any more" : undefined}>
                      {linkName(section, link.target, link.label)}{gone ? ' (gone)' : ''}
                    </span>
                    <button class="remove" onclick={() => run(() => unlinkFromProject(link.id))} aria-label="Unlink {link.label || link.target}" title="Unlink">×</button>
                  </li>
                {/each}
              </ul>
            {/if}
            {#if free.length}
              <select class="add" onchange={(e) => addLink(section, e.currentTarget)} aria-label="Link to a {section.title.toLowerCase()}">
                <option value="">Link…</option>
                {#each free as option (option.target)}
                  <option value={option.target}>{option.name}</option>
                {/each}
              </select>
            {:else if !section.options.length}
              <p class="hint">{section.empty}</p>
            {/if}
          </section>
        {/each}
      {/if}

      {#if editing && $teamStatus}
        <section>
          <h3>Sharing</h3>
          {#if shared}
            <p class="hint">
              Shared on the team server. You're {shared.role === 'owner' ? 'its owner' : `an ${shared.role}`}, and
              {shared.member_count === 1 ? 'nobody else is in it yet' : `${shared.member_count} people are in it`}. It
              and its Gantt charts sync with everyone in it.
            </p>
          {:else if $teamStatus.state === 'connected'}
            <p class="hint">
              Share it with people on your team server. It goes with its links and linked Gantt charts; everything else
              stays yours.
            </p>
            <button onclick={share} disabled={busy}>Share on the team server…</button>
          {:else}
            <p class="hint">To share it, sign in to the team server in Settings → Team Server.</p>
          {/if}
        </section>
      {/if}

      {#if error}<p class="error" role="alert">{error}</p>{/if}
    </div>

    <div slot="footer" class="footer">
      {#if editing}
        <button class="danger" onclick={remove}>Delete project</button>
        <span class="grow"></span>
        <button class="primary" onclick={close}>Done</button>
      {:else}
        <span class="grow"></span>
        <button onclick={close}>Cancel</button>
        <button class="primary" onclick={create} disabled={busy}>Create project</button>
      {/if}
    </div>
  </Modal>
{/if}

<style>
  .editor {
    display: flex;
    flex-direction: column;
    gap: 16px;
    /* The window has room for so much; the rest scrolls. */
    max-height: calc(95vh - 150px);
    overflow-y: auto;
    padding-right: 4px;
    font-size: 13px;
    color: var(--text-main);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .field span,
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  input:not([type='radio']) {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 7px 10px;
    font-size: 14px;
    outline: none;
  }
  input:not([type='radio']):focus {
    border-color: var(--border-focus);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    align-items: flex-start;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }
  .folders {
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .folders li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
  }
  .folders li + li {
    border-top: 1px solid var(--border);
  }
  .none {
    color: var(--text-muted);
  }
  .main {
    display: flex;
    cursor: pointer;
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .where {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .where .path {
    flex: none;
  }
  .note {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note.missing {
    color: #f87171;
  }
  button.link {
    border: none;
    background: none;
    padding: 0;
    font-size: inherit;
    color: var(--border-focus);
    text-decoration: underline;
  }
  .badge {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 8px;
    background: var(--selection);
    color: var(--text-main);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 12px;
    font-size: 12px;
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 16px;
    padding: 0 6px;
  }
  .remove:hover {
    color: var(--text-main);
  }
  .primary {
    background: var(--border-focus);
    border-color: var(--border-focus);
    color: var(--accent-text);
  }
  .danger:hover:not(:disabled) {
    border-color: #f87171;
    color: #f87171;
  }
  .gone {
    color: var(--text-muted);
    font-style: italic;
  }
  .add {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 5px 8px;
    font-size: 12px;
    max-width: 100%;
  }
  .error {
    margin: 0;
    color: #f87171;
    font-size: 12px;
  }
  .footer {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
  }
  .grow {
    flex: 1;
  }
</style>
