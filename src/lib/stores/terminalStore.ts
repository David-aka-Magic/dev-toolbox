import { writable, get } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { settings } from '$lib/stores/settingsStore';
import { commandInput, isScriptLanguage, languageShell, shellKind, type ShellKind } from '$lib/utils/terminalInput';

export type Terminal = {
  id: string;
  title: string;
  profile: string; // 'pwsh', 'cmd', 'wsl', 'git-bash'
};

// 1. Create the store
export const terminals = writable<Terminal[]>([
  { id: crypto.randomUUID(), title: 'Terminal 1', profile: 'pwsh' }
]);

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

// --- HELPER ACTIONS ---

export function setActiveTerminal(id: string) {
  activeTabId.set(id);
}

export function createTerminal(profile: string = 'pwsh') {
  const newId = crypto.randomUUID();
  
  terminals.update(all => {
    const num = all.length + 1;
    // Pretty names for profiles
    let title = `Terminal ${num}`;
    if (profile === 'cmd') title = `CMD ${num}`;
    if (profile === 'git-bash') title = `Git ${num}`;
    if (profile === 'wsl') title = `WSL ${num}`;
    
    return [...all, { id: newId, title, profile }];
  });
  
  // Set as active immediately
  activeTabId.set(newId);
}

export function closeTerminal(id: string) {
  waitingInput.delete(id);
  invoke('close_terminal', { id });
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
const BASH_PROMPT_UP = '\x1b[?2004h';
const BASH_START_LIMIT_MS = 5000;

function isBash(id: string): boolean {
  return shellOf(get(terminals).find((t) => t.id === id)?.profile ?? 'pwsh') === 'bash';
}

function shellOf(profile: string) {
  return shellKind(profile === 'default' ? get(settings).termShellPath : profile);
}

function writeWaitingInput(id: string) {
  const waiting = waitingInput.get(id);
  if (waiting) {
    waitingInput.delete(id);
    invoke('write_to_terminal', { id, data: waiting });
  }
}

export function markTerminalReady(id: string) {
  if (isBash(id)) setTimeout(() => writeWaitingInput(id), BASH_START_LIMIT_MS);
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
  const current = get(terminals).find((t) => t.id === get(activeTabId))?.profile ?? 'pwsh';
  const wanted = languageShell(language);
  const profile = wanted && shellOf(current) !== wanted ? SHELL_PROFILES[wanted] : current;
  createTerminal(profile);
  const data = commandInput(command, shellOf(profile)) + (pressEnter ? '\r' : '');

  waitingInput.set(get(activeTabId), data);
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
        return { ...t, title: newTitle };
      }
      return t;
    });
  });
}