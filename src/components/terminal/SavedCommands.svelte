<script lang="ts">
  // The list of saved commands in the side bar beside the terminal. Those in the active project
  // come first, then those for the folder the terminal is in, and those for other folders are
  // tucked away at the end. One in a shared project is asked about before it runs when someone
  // else changed it (see checkSavedCommand).
  import { homeDir } from '@tauri-apps/api/path';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { pinName } from '$lib/stores/pinnedStore';
  import { activeProject, forgetLinkedTarget, linkToProject, projectLinks, toggleProjectLink } from '$lib/stores/projectStore';
  import { savedCommands, type SavedCommand } from '$lib/stores/savedCommandStore';
  import { checkSavedCommand, folderInUse, runSavedCommand, savedCommandName, sendToNewTerminal, sendToTerminalInUse } from '$lib/stores/terminalStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { isSamePath } from '../filesystem/hooks/fileUtils';
  import ContextMenu from '../ui/ContextMenu.svelte';
  import Modal from '../ui/Modal.svelte';
  import ItemHistory from '../layout/ItemHistory.svelte';
  import { historyAvailable } from '$lib/stores/teamServerStore';
  import Checkbox from '../ui/forms/Checkbox.svelte';

  type Option = { label: string; action: string; danger?: boolean; disabled?: boolean; run?: () => void };

  const SEPARATOR: Option = { label: 'SEPARATOR', action: '' };

  let menu = $state.raw<{ x: number; y: number; options: Option[]; id?: string } | null>(null);
  /** What's in the window for adding or changing one. */
  let editing = $state<SavedCommand | null>(null);
  let isNew = $state(false);
  let tied = $state(false);
  /** The folder it gets when it's tied to one. */
  let folder = $state('');
  let showOthers = $state(false);
  /** The command whose history is open. */
  let historyOf = $state<SavedCommand | null>(null);

  const isHere = (command: SavedCommand) => !!command.folder && isSamePath(command.folder, $folderInUse ?? '');
  const inProject = (command: SavedCommand) => $projectLinks.has('command', command.id);
  const linked = $derived($savedCommands.filter(inProject));
  const rest = $derived($savedCommands.filter((command) => !inProject(command)));
  const here = $derived(rest.filter(isHere));
  const anywhere = $derived(rest.filter((command) => !command.folder));
  const others = $derived(rest.filter((command) => command.folder && !isHere(command)));
  const ready = $derived(!!editing?.command.trim() && (!tied || !!folder));

  // Terminals start in the home folder, so being there doesn't say what a command is for.
  let home = '';
  homeDir().then((path) => (home = path)).catch(() => {});

  export function add() {
    isNew = true;
    folder = $folderInUse ?? '';
    tied = !!folder && !isSamePath(folder, home);
    editing = { id: crypto.randomUUID(), name: '', command: '', run: true };
  }

  function edit(command: SavedCommand) {
    isNew = false;
    folder = command.folder ?? $folderInUse ?? '';
    tied = !!command.folder;
    editing = { ...command };
  }

  function save() {
    if (!editing || !ready) return;
    savedCommands.save({
      ...editing,
      name: editing.name.trim(),
      command: editing.command.trim(),
      folder: tied ? folder : undefined,
    });
    // Made in a project, it's linked to it, the same as a new snippet. It's saved
    // first, so that in a shared project it's there to be shared.
    if (isNew && $activeProject) {
      const { id } = editing;
      const projectId = $activeProject.id;
      savedCommands
        .written()
        .then(() => linkToProject(projectId, 'command', id))
        .catch((e: unknown) => console.error('Could not link the command:', e));
    }
    editing = null;
  }

  /** Runs, or types, what the command says, once it's been checked. */
  async function send(command: SavedCommand, how: (text: string) => void, verb = 'Run') {
    const text = await checkSavedCommand(command, verb);
    if (text !== null) how(text);
  }

  async function chooseFolder() {
    const path = await openDialog({ title: 'Choose a folder', directory: true, defaultPath: folder || undefined });
    if (typeof path === 'string') folder = path;
  }

  function hint(command: SavedCommand): string {
    const where = command.folder && !isHere(command) ? `a new tab in ${command.folder}` : 'the terminal';
    return `${command.command}\n\nClick to ${command.run ? 'run' : 'type'} it in ${where}, right-click for more`;
  }

  const firstLine = ({ command }: SavedCommand) => command.replace(/\s*\n[^]*/, ' …');

  async function remove(command: SavedCommand) {
    const yes = await confirmAction(`Delete "${savedCommandName(command)}" from your saved commands?`, { title: 'Delete command', confirm: 'Delete', danger: true });
    if (!yes) return;
    savedCommands.remove(command.id);
    forgetLinkedTarget('command', command.id).catch((e) => console.error('Could not unlink the command:', e));
  }

  /** `group` is the part of the list it's in. */
  function openMenu(e: MouseEvent, command?: SavedCommand, group: SavedCommand[] = []) {
    e.preventDefault();
    e.stopPropagation();
    const options: Option[] = [];
    if (command) {
      const at = group.findIndex((c) => c.id === command.id);
      const current = $folderInUse;
      options.push(
        { label: command.folder && !isHere(command) ? 'Run Here' : 'Run', action: 'run', run: () => send(command, (text) => sendToTerminalInUse(text, true)) },
        { label: 'Run in New Tab', action: 'run_new', run: () => send(command, (text) => sendToNewTerminal(text, true, command.folder)) },
        { label: 'Type Without Running', action: 'type', run: () => send(command, (text) => sendToTerminalInUse(text, false), 'Type') },
        { label: 'Copy', action: 'copy', run: () => navigator.clipboard.writeText(command.command) },
        SEPARATOR,
        { label: 'Edit', action: 'edit', run: () => edit(command) },
        ...($historyAvailable ? [{ label: 'History', action: 'history', run: () => (historyOf = command) }] : []),
        ...($activeProject
          ? [
              {
                label: inProject(command) ? `Take Out of ${$activeProject.name}` : `Add to ${$activeProject.name}`,
                action: 'project',
                run: () => {
                  toggleProjectLink('command', command.id).catch((e) => console.error('Could not link the command:', e));
                },
              },
            ]
          : []),
        ...(current && !isHere(command)
          ? [{ label: `Tie to ${pinName(current)}`, action: 'tie', run: () => savedCommands.save({ ...command, folder: current }) }]
          : []),
        ...(command.folder
          ? [{ label: `Untie from ${pinName(command.folder)}`, action: 'untie', run: () => savedCommands.save({ ...command, folder: undefined }) }]
          : []),
        { label: 'Move Up', action: 'up', disabled: at === 0, run: () => savedCommands.swap(command.id, group[at - 1].id) },
        { label: 'Move Down', action: 'down', disabled: at === group.length - 1, run: () => savedCommands.swap(command.id, group[at + 1].id) },
        { label: 'Delete', action: 'delete', danger: true, run: () => remove(command) },
        SEPARATOR,
      );
    }
    options.push({ label: 'New Command', action: 'new', run: add });
    menu = { x: e.clientX, y: e.clientY, options, id: command?.id };
  }

  function act(action: string) {
    const run = menu?.options.find((option) => option.action === action)?.run;
    menu = null;
    run?.();
  }

  function onkeydown(e: KeyboardEvent) {
    // Shift+Enter is for another line, the same as in PowerShell.
    if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    save();
  }

  const focus = (element: HTMLElement) => element.focus();
</script>

{#snippet folderIcon()}
  <svg class="folder-icon" viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 4a1 1 0 0 1 1-1h3.6l1.6 1.8h5.8a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z" /></svg>
{/snippet}

{#snippet projectIcon()}
  <svg class="folder-icon" viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="2" width="5" height="5" rx="1" /><rect x="9" y="2" width="5" height="5" rx="1" /><rect x="2" y="9" width="5" height="5" rx="1" /><rect x="9" y="9" width="5" height="5" rx="1" /></svg>
{/snippet}

{#snippet list(group: SavedCommand[])}
  {#each group as command (command.id)}
    {@const elsewhere = command.folder && !isHere(command)}
    <button
      class="command"
      class:menu-open={menu?.id === command.id}
      title={hint(command)}
      onclick={() => runSavedCommand(command)}
      oncontextmenu={(e) => openMenu(e, command, group)}
    >
      <svg class="icon" viewBox="0 0 16 16" aria-hidden="true">
        {#if command.run}<path d="M5 3.5v9l7-4.5z" />{:else}<path d="M3 4.5 6.5 8 3 11.5M8.5 12H13" />{/if}
      </svg>
      <span class="text">
        <span class="name" class:code={!command.name}>{savedCommandName(command)}</span>
        {#if command.name}<span class="code under">{firstLine(command)}</span>{/if}
        {#if elsewhere}<span class="under">in {pinName(command.folder!)}</span>{/if}
      </span>
    </button>
  {/each}
{/snippet}

<div class="commands" role="presentation" oncontextmenu={(e) => openMenu(e)}>
  {#if linked.length && $activeProject}
    <div class="group" title="Saved commands linked to {$activeProject.name}">{@render projectIcon()}<span>In {$activeProject.name}</span></div>
    {@render list(linked)}
    {#if rest.length}<div class="line"></div>{/if}
  {/if}
  {#if here.length}
    <div class="group" title={$folderInUse}>{@render folderIcon()}<span>{pinName($folderInUse ?? '')}</span></div>
    {@render list(here)}
    {#if anywhere.length}<div class="line"></div>{/if}
  {/if}
  {@render list(anywhere)}
  {#if others.length}
    {#if here.length || anywhere.length}<div class="line"></div>{/if}
    <button class="group" aria-expanded={showOthers} onclick={() => (showOthers = !showOthers)}>
      <svg class="arrow" class:turned={!showOthers} width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><polyline points="6 9 12 15 18 9"></polyline></svg>
      <span>Other folders ({others.length})</span>
    </button>
    {#if showOthers}{@render list(others)}{/if}
  {/if}
  {#if !$savedCommands.length}
    <div class="empty">
      Save the commands you use a lot, then click one to run it.
      <button class="first" onclick={add}>Add a command</button>
    </div>
  {/if}
</div>

{#if menu}
  {#key menu}
    <ContextMenu x={menu.x} y={menu.y} options={menu.options} onclose={() => (menu = null)} onclick={act} />
  {/key}
{/if}

{#if historyOf}
  <ItemHistory
    kind="saved_commands"
    id={historyOf.id}
    name={savedCommandName(historyOf)}
    labels={{ 'data.command': 'Command', 'data.name': 'Name', 'data.folder': 'Folder', 'data.run': 'Runs right away' }}
    onclose={() => (historyOf = null)}
  />
{/if}

{#if editing}
  <Modal open title={isNew ? 'New Command' : 'Edit Command'} width="440px" on:close={() => (editing = null)}>
    <div class="form">
      <label>
        Command
        <textarea class="code" rows="3" spellcheck="false" placeholder="git status" bind:value={editing.command} use:focus {onkeydown}></textarea>
        <span class="hint">Shift+Enter adds another line.</span>
      </label>
      <label>
        Name (optional)
        <input placeholder="What changed?" bind:value={editing.name} {onkeydown} />
      </label>
      <div>
        <Checkbox label="Only for one folder" bind:checked={tied} />
        {#if tied}
          <div class="folder">
            {@render folderIcon()}
            <span class="path" title={folder}>{folder || 'No folder chosen'}</span>
            <button class="first" onclick={chooseFolder}>Change…</button>
          </div>
          <p class="hint">It shows at the top of the list when the terminal is in this folder.</p>
        {:else}
          <p class="hint">It shows in the list whichever folder you are in.</p>
        {/if}
      </div>
      <div>
        <Checkbox label="Run it right away" bind:checked={editing.run} />
        <p class="hint">
          {editing.run ? 'Clicking it runs it in the terminal you are using.' : 'Clicking it types it in the terminal, so you can finish it and press Enter yourself.'}
        </p>
      </div>
    </div>
    <div slot="footer" class="buttons">
      <button onclick={() => (editing = null)}>Cancel</button>
      <button class="save" disabled={!ready} onclick={save}>Save</button>
    </div>
  </Modal>
{/if}

<style>
  .commands { display: flex; flex-direction: column; gap: 2px; box-sizing: border-box; min-height: 100%; padding: 0 4px 8px; }

  .command {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .command:hover { background: var(--hover-bg); }
  .command:focus-visible, .command.menu-open { outline: 1px solid var(--border-focus); outline-offset: -1px; }

  .icon { flex: none; width: 14px; height: 14px; fill: none; stroke: var(--text-muted); stroke-width: 1.3; stroke-linecap: round; stroke-linejoin: round; }
  .command:hover .icon { stroke: var(--border-focus); }
  .text { display: flex; flex: 1; flex-direction: column; gap: 2px; min-width: 0; }
  .text span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .code { font-family: 'Cascadia Mono', Consolas, monospace; font-size: 12px; }
  .under { color: var(--text-muted); font-size: 11px; }

  .group {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    text-align: left;
  }
  .group span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.group { cursor: pointer; }
  button.group:hover { background: var(--hover-bg); color: var(--text-main); }
  .folder-icon { flex: none; width: 13px; height: 13px; fill: none; stroke: currentColor; stroke-width: 1.2; stroke-linejoin: round; }
  .arrow { flex: none; transition: transform 0.15s; }
  .arrow.turned { transform: rotate(-90deg); }
  .line { flex: none; height: 1px; margin: 4px 8px; background: var(--border); }

  .folder { display: flex; align-items: center; gap: 8px; margin-top: 8px; color: var(--text-main); font-size: 12px; }
  .path { flex: 1; min-width: 0; overflow-wrap: anywhere; }

  .empty { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 4px 8px; color: var(--text-muted); font-size: 12px; line-height: 1.4; }

  /* Scrolls in a window that's too small for it. */
  .form { display: flex; flex-direction: column; gap: 16px; max-height: calc(95vh - 170px); overflow-y: auto; }
  .form > * { flex: none; }
  .form label { display: flex; flex-direction: column; gap: 6px; color: var(--text-main); font-size: 13px; }
  .form input:not([type='checkbox']), textarea {
    box-sizing: border-box;
    width: 100%;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    outline: none;
    background: var(--bg-input);
    color: var(--text-main);
    font-size: 13px;
  }
  .form input:not([type='checkbox']) { font-family: inherit; }
  textarea { resize: vertical; max-height: 40vh; }
  .form input:focus, textarea:focus { border-color: var(--border-focus); }
  .hint { margin: 0; color: var(--text-muted); font-size: 12px; }
  p.hint { margin-top: 6px; }

  .buttons { display: flex; gap: 10px; }
  .buttons button, .first {
    padding: 7px 16px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: transparent;
    color: var(--text-main);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .first { padding: 4px 10px; font-size: 12px; }
  .buttons button:hover:not(:disabled), .first:hover { background: var(--hover-bg); }
  .buttons .save { border-color: var(--border-focus); background: var(--border-focus); color: var(--accent-text); }
  .buttons .save:hover:not(:disabled) { background: var(--border-focus); filter: brightness(1.1); }
  .buttons button:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
