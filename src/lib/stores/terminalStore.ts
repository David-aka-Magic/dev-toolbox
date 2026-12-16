import { derived, writable, get } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { currentPath } from '$lib/stores/path';
import { pinName } from '$lib/stores/pinnedStore';
import { projectFolder, projects } from '$lib/stores/projectStore';
import { teamStatus } from '$lib/stores/teamServerStore';
import { confirmAction, showMessage } from '$lib/utils/confirmDialog';
import type { SavedCommand } from '$lib/stores/savedCommandStore';
import { currentView } from '$lib/stores/viewStore';
import { addBeside, paneAt, paneBeside, placePanes, removePane, setShare, type PaneLayout, type PaneSide, type SplitDirection } from '$lib/utils/paneLayout';
import { isSamePath } from '../../components/filesystem/hooks/fileUtils';
import { commandInput, isScriptLanguage, languageShell, shellKind, type ShellKind } from '$lib/utils/terminalInput';

/** A terminal in a tab. A tab has one, or several when it's split. */
export type TerminalPane = {
  id: string;
  profile: string; // 'pwsh', 'cmd', 'wsl', 'git-bash'
  /** The folder to start in, if not the home folder. */
  folder?: string;
  /** Counts up, for keeping them in the same order in the page when they move between tabs. */
  order: number;
  /** The title of the tab it was dragged from, to give back when it gets its own tab again. */
  tabTitle?: string;
  /** Whether that title was typed in by the user. */
  named?: boolean;
};

export type TerminalTab = {
  id: string;
  title: string;
  /** Whether the title was typed in by the user. */
  named?: boolean;
  panes: TerminalPane[];
  layout: PaneLayout;
  /** The pane that's typed in. */
  activePane: string;
};

export const SHELLS = [
  { id: 'pwsh', label: 'PowerShell', icon: '⚡' },
  { id: 'cmd', label: 'Command Prompt', icon: '💻' },
  { id: 'git-bash', label: 'Git Bash', icon: '🌲' },
  { id: 'wsl', label: 'WSL', icon: '🐧' },
];

let paneCount = 0;

function newPane(profile: string, folder?: string): TerminalPane {
  return { id: crypto.randomUUID(), profile, folder, order: paneCount++ };
}

function newTab(title: string, pane: TerminalPane): TerminalTab {
  return { id: crypto.randomUUID(), title, panes: [pane], layout: { pane: pane.id }, activePane: pane.id };
}

// 1. Create the store
export const terminals = writable<TerminalTab[]>([newTab('Terminal 1', newPane('pwsh'))]);

// 2. EXPORT ALIAS
export { terminals as tabs }; 

export const activeTabId = writable<string>('');

// Initialize activeTabId if strictly empty
terminals.subscribe(all => {
  const current = get(activeTabId);
  if (all.length > 0 && !all.find(t => t.id === current)) {
     activeTabId.set(all[0].id);
  }
});

const activePane = derived([terminals, activeTabId], ([$terminals, $activeTabId]) => {
  const tab = $terminals.find((t) => t.id === $activeTabId);
  return tab?.panes.find((p) => p.id === tab.activePane);
});

/** The folder each terminal is in, for the ones whose prompt shows it (PowerShell). */
export const paneFolders = writable<Record<string, string>>({});

/** Where a terminal is, or else where it started. */
function folderOf(pane: TerminalPane | undefined): string | undefined {
  return pane && (get(paneFolders)[pane.id] ?? pane.folder);
}

/** The folder of the terminal in use, if it's known. */
export const folderInUse = derived([activePane, paneFolders], ([$pane, $folders]) => $pane && ($folders[$pane.id] ?? $pane.folder));

// The folder tree beside the terminals follows the one in use.
activePane.subscribe((pane) => {
  const folder = folderOf(pane);
  if (folder) currentPath.set(folder);
});

export function noteTerminalFolder(id: string, folder: string) {
  if (get(paneFolders)[id] !== folder) paneFolders.update((all) => ({ ...all, [id]: folder }));
  if (get(activePane)?.id === id) currentPath.set(folder);
}

// --- HELPER ACTIONS ---

export function setActiveTerminal(id: string) {
  activeTabId.set(id);
}

/** Opens a tab, and returns the ID of the terminal in it. */
/** A new tab, in `folder` if one is given, or else the active project's folder if there is one. */
export function createTerminal(profile: string = 'pwsh', folder?: string): string {
  const tab = newTab('', newPane(profile, folder ?? projectFolder()));

  terminals.update(all => {
    const num = all.length + 1;
    // Pretty names for profiles
    let title = `Terminal ${num}`;
    if (profile === 'cmd') title = `CMD ${num}`;
    if (profile === 'git-bash') title = `Git ${num}`;
    if (profile === 'wsl') title = `WSL ${num}`;
    if (folder) title = pinName(folder);

    return [...all, { ...tab, title }];
  });

  // Set as active immediately
  activeTabId.set(tab.id);
  return tab.activePane;
}

/** The shell of the terminal in use, for a new one that isn't asked for by its shell. */
function profileInUse(): string {
  return get(activePane)?.profile ?? 'pwsh';
}

function updateTab(id: string, how: (tab: TerminalTab) => TerminalTab) {
  terminals.update((all) => all.map((t) => (t.id === id ? how(t) : t)));
}

const tabOfPane = (paneId: string) => get(terminals).find((t) => t.panes.some((p) => p.id === paneId));

/** Splits the terminal in use. The new one starts in the same folder, with the same shell unless another is asked for. */
export function splitTerminal(direction: SplitDirection, profile: string = profileInUse()) {
  const from = get(activePane);
  if (!from) {
    createTerminal(profile);
    return;
  }
  const pane = newPane(profile, folderOf(from));
  updateTab(get(activeTabId), (tab) => ({
    ...tab,
    panes: [...tab.panes, pane],
    layout: addBeside(tab.layout, from.id, { pane: pane.id }, direction === 'row' ? 'right' : 'down'),
    activePane: pane.id,
  }));
}

/** A tab with one of its terminals taken out, or null if it was the only one. */
function withoutPane(tab: TerminalTab, id: string): TerminalTab | null {
  const layout = removePane(tab.layout, id);
  if (!layout) return null;
  // The typing goes to the one that gets its space.
  const { x, y, width, height } = placePanes(tab.layout).panes[id];
  const next = paneAt(layout, x + width / 2, y + height / 2) ?? tab.panes.find((p) => p.id !== id)!.id;
  return {
    ...tab,
    panes: tab.panes.filter((p) => p.id !== id),
    layout,
    activePane: tab.activePane === id ? next : tab.activePane,
  };
}

/** Closes one terminal of a split tab, or the tab if there's only one in it. */
export function closePane(id: string) {
  const tab = tabOfPane(id);
  if (!tab) return;
  const rest = withoutPane(tab, id);
  if (!rest) {
    closeTerminal(tab.id);
    return;
  }
  endShell(id);
  updateTab(tab.id, () => rest);
}

/** Moves everything in a tab next to a terminal in another one. What's running keeps running. */
export function moveTabBeside(tabId: string, target: string, side: PaneSide) {
  const from = get(terminals).find((t) => t.id === tabId);
  const to = tabOfPane(target);
  if (!from || !to || from === to) return;
  const moved = from.panes.length === 1 ? [{ ...from.panes[0], tabTitle: from.title, named: from.named }] : from.panes;
  activeTabId.set(to.id);
  terminals.update((all) =>
    all
      .filter((t) => t !== from)
      .map((t) =>
        t === to
          ? { ...t, panes: [...t.panes, ...moved], layout: addBeside(t.layout, target, from.layout, side), activePane: from.activePane }
          : t,
      ),
  );
}

/** Moves one terminal next to another, in the same tab or a different one. */
export function movePaneBeside(id: string, target: string, side: PaneSide) {
  const from = tabOfPane(id);
  const to = tabOfPane(target);
  if (!from || !to || id === target) return;
  const rest = withoutPane(from, id);
  if (!rest) {
    moveTabBeside(from.id, target, side);
    return;
  }
  const pane = from.panes.find((p) => p.id === id)!;
  const add = (t: TerminalTab): TerminalTab => ({
    ...t,
    panes: [...t.panes, pane],
    layout: addBeside(t.layout, target, { pane: id }, side),
    activePane: id,
  });
  terminals.update((all) => all.map((t) => (t === from ? (from === to ? add(rest) : rest) : t === to ? add(t) : t)));
  activeTabId.set(to.id);
}

/** Gives a terminal of a split tab its own tab, after the one it was in. */
export function movePaneToTab(id: string) {
  const from = tabOfPane(id);
  const rest = from && withoutPane(from, id);
  if (!rest) return;
  const { tabTitle, named, ...pane } = from.panes.find((p) => p.id === id)!;
  const tab = { ...newTab(tabTitle ?? paneLabel(pane), pane), named };
  terminals.update((all) => all.flatMap((t) => (t === from ? [rest, tab] : [t])));
  activeTabId.set(tab.id);
}

/** What to call a terminal: the name its tab was given, or else its shell. */
export function paneLabel(pane: TerminalPane): string {
  return (pane.named && pane.tabTitle) || (SHELLS.find((s) => s.id === pane.profile)?.label ?? 'Terminal');
}

export function setActivePane(id: string) {
  const tab = tabOfPane(id);
  if (tab && tab.activePane !== id) updateTab(tab.id, (t) => ({ ...t, activePane: id }));
}

/** Goes to the terminal next to the one in use. */
export function goToPane(side: PaneSide) {
  const tab = get(terminals).find((t) => t.id === get(activeTabId));
  const next = tab && paneBeside(tab.layout, tab.activePane, side);
  if (next) setActivePane(next);
}

export function resizeSplit(tabId: string, splitId: string, share: number) {
  updateTab(tabId, (tab) => ({ ...tab, layout: setShare(tab.layout, splitId, share) }));
}

function endShell(id: string) {
  waitingInput.delete(id);
  takesInput.delete(id);
  invoke('close_terminal', { id });
  paneFolders.update(({ [id]: _, ...others }) => others);
}

/** Shows a new terminal tab that starts in a folder. */
export function openTerminalIn(folder: string) {
  createTerminal(profileInUse(), folder);
  currentView.set('terminal');
}

/** Closes a tab and everything in it. */
export function closeTerminal(id: string) {
  get(terminals).find((t) => t.id === id)?.panes.forEach((p) => endShell(p.id));
  terminals.update(all => {
    // FIX: Allow closing the last terminal
    const remaining = all.filter(t => t.id !== id);

    // Switch active tab if needed
    if (id === get(activeTabId)) {
        if (remaining.length > 0) {
            activeTabId.set(remaining[remaining.length - 1].id);
        } else {
            activeTabId.set('');
        }
    }

    return remaining;
  });
}

// Input for a terminal that can't take it yet. Nothing can be written before its shell
// has been started. PowerShell and Command Prompt then hold on to what's typed until
// they're ready, but Bash runs any lines that reach it before its prompt is up. It
// announces its prompt by turning on bracketed paste, so it's given until then, or
// until the limit if it has that turned off.
const waitingInput = new Map<string, string>();
/** The terminals that can be written to. */
const takesInput = new Set<string>();
const BASH_PROMPT_UP = '\x1b[?2004h';
const BASH_START_LIMIT_MS = 5000;

function isBash(id: string): boolean {
  return shellOf(tabOfPane(id)?.panes.find((p) => p.id === id)?.profile ?? 'pwsh') === 'bash';
}

function shellOf(profile: string) {
  return shellKind(profile === 'default' ? get(settings).termShellPath : profile);
}

function writeWaitingInput(id: string) {
  takesInput.add(id);
  const waiting = waitingInput.get(id);
  if (waiting) {
    waitingInput.delete(id);
    invoke('write_to_terminal', { id, data: waiting });
  }
}

export function markTerminalReady(id: string) {
  if (isBash(id)) {
    setTimeout(() => {
      // Unless it was closed in the meantime.
      if (tabOfPane(id)) writeWaitingInput(id);
    }, BASH_START_LIMIT_MS);
  }
  else writeWaitingInput(id);
}

export function noteTerminalOutput(id: string, output: string) {
  if (output.includes(BASH_PROMPT_UP)) writeWaitingInput(id);
}

const SHELL_PROFILES: Record<ShellKind, string> = { powershell: 'pwsh', cmd: 'cmd', bash: 'git-bash' };

/**
 * Type a command into a new terminal tab, so that it can't land in a program another tab
 * is running. It runs the shell its language asks for, or else the same one as the tab in
 * use. However many lines it has, nothing runs before Enter is pressed.
 */
export function sendCommandToTerminal(command: string, pressEnter: boolean, language = '') {
  const current = profileInUse();
  const wanted = languageShell(language);
  const profile = wanted && shellOf(current) !== wanted ? SHELL_PROFILES[wanted] : current;
  const id = createTerminal(profile);
  const data = commandInput(command, shellOf(profile)) + (pressEnter ? '\r' : '');

  waitingInput.set(id, data);
}

/** Goes to the end of what a terminal shows, and types there. Each one adds its own. */
export const terminalFocus = new Map<string, () => void>();

/** Type a command into the terminal in use, or into a new one if there's none. */
export function sendToTerminalInUse(command: string, pressEnter: boolean) {
  const pane = get(activePane);
  if (!pane) {
    sendCommandToTerminal(command, pressEnter);
    return;
  }
  const { id, profile } = pane;
  const data = commandInput(command, shellOf(profile)) + (pressEnter ? '\r' : '');
  if (takesInput.has(id)) invoke('write_to_terminal', { id, data });
  else waitingInput.set(id, (waitingInput.get(id) ?? '') + data);
  terminalFocus.get(id)?.();
}

/** Type a command into a new tab, with the same shell as the terminal in use, and the same folder unless another is asked for. */
export function sendToNewTerminal(command: string, pressEnter: boolean, folder = get(folderInUse)) {
  const profile = profileInUse();
  const id = createTerminal(profile, folder);
  waitingInput.set(id, commandInput(command, shellOf(profile)) + (pressEnter ? '\r' : ''));
}

/** What a saved command is called: without a name, its first line. */
export const savedCommandName = ({ name, command }: SavedCommand) => name || command.replace(/\s*\n[^]*/, ' …');

/** What toolkit.db says to ask about before running a saved command (local_data.rs's `Unchecked`). */
interface Unchecked {
  command: string;
  project_id: string;
  changed_by: string | null;
}

/**
 * A saved command shared in a project runs on this computer, whoever wrote it. So when
 * what it says isn't what you wrote or already approved here, this shows it and asks
 * first. Gives back the text to run or type, or null when it shouldn't.
 */
export async function checkSavedCommand(saved: SavedCommand, verb = 'Run'): Promise<string | null> {
  let check: Unchecked | null;
  try {
    check = await invoke<Unchecked | null>('saved_command_check', { id: saved.id });
  } catch (e) {
    await showMessage(`Couldn't check this command before running it: ${e}`, { title: 'Saved command' });
    return null;
  }
  if (!check) return saved.command;
  const project = get(projects).find((p) => p.id === check.project_id)?.name ?? 'a shared project';
  const me = get(teamStatus)?.user?.username;
  const who = !check.changed_by ? 'someone in it' : check.changed_by === me ? 'you, on another computer' : check.changed_by;
  const yes = await confirmAction(
    `"${savedCommandName(saved)}" is shared in ${project}, and what it says was last changed by ${who}. ` +
      `It runs on this computer, so check what it does first. You're only asked again when it changes.`,
    { title: `${verb} this command?`, confirm: verb, code: check.command, safe: true },
  );
  if (!yes) return null;
  await invoke('saved_command_approve', { id: saved.id, command: check.command });
  return check.command;
}

/** Runs or types a saved command. One for another folder gets a new tab there, as it wouldn't work in this one. */
export async function runSavedCommand(saved: SavedCommand) {
  const { run, folder } = saved;
  const command = await checkSavedCommand(saved, run ? 'Run' : 'Type');
  if (command === null) return;
  if (folder && !isSamePath(folder, get(folderInUse) ?? '')) sendToNewTerminal(command, run, folder);
  else sendToTerminalInUse(command, run);
}

/**
 * Run a note's code block in a new terminal tab. A script's path is a Windows one, so
 * it goes to PowerShell whatever the current tab is, since WSL couldn't find it.
 */
export async function runCodeInTerminal(code: string, pressEnter: boolean, language: string) {
  if (!isScriptLanguage(language)) {
    sendCommandToTerminal(code, pressEnter, language);
    return;
  }
  const command = await invoke<string>('prepare_script', { language: language.toLowerCase(), code });
  sendCommandToTerminal(command, pressEnter, 'powershell');
}

export function renameTerminal(id: string, newTitle: string) {
  terminals.update(all => {
    return all.map(t => {
      if (t.id === id) {
        return { ...t, title: newTitle, named: true };
      }
      return t;
    });
  });
}