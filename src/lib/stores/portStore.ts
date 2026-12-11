// What's listening on which port, for the System Monitor and the command palette.
import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { confirmAction, showMessage } from '$lib/utils/confirmDialog';

// Matches src-tauri/src/ports.rs.
type Owner = 'program' | 'container' | 'docker' | 'wsl' | 'windows' | 'own' | 'gone';
export type OpenPort = {
  port: number;
  addresses: string[];
  network: boolean;
  owner: Owner;
  name: string;
  pid: number;
  started: number;
  path: string | null;
  arguments: string;
  folder: string | null;
  container: string | null;
};

/** Why some can't be ended. */
export const PORT_REASONS: Partial<Record<Owner, string>> = {
  docker: 'This belongs to Docker itself. Ending it would stop all your containers.',
  wsl: 'This runs inside WSL. Stop it there.',
  windows: 'This is part of Windows.',
  own: 'This is Dev Toolkit.',
  gone: 'The program that opened this has ended, but something it started still holds the port.',
};

export const openPorts = writable<OpenPort[]>([]);
export const portsError = writable('');
/** The ones being ended, by key. */
export const endingPorts = writable<Record<string, boolean>>({});

export const portKey = (p: OpenPort) => `${p.port}:${p.container ?? p.pid}`;

export async function refreshPorts() {
  try {
    openPorts.set(await invoke<OpenPort[]>('ports_list'));
    portsError.set('');
  } catch (e) {
    portsError.set(String(e));
  }
}

export function portName(p: OpenPort): string {
  if (p.owner === 'gone') return 'A program that has ended';
  if (p.owner === 'wsl') return 'A program in WSL';
  if (p.owner === 'docker') return 'Docker';
  return p.name.replace(/\.exe$/i, '');
}

/** Which project or script it is, since most dev servers are just "node" or "python". */
export function portDetails(p: OpenPort): string {
  if (p.owner === 'container') return 'Docker container';
  if (p.owner !== 'program') return '';
  const isOwnFolder = p.folder && p.path?.toLowerCase().startsWith(`${p.folder.toLowerCase()}\\`);
  const folder = isOwnFolder ? '' : (p.folder ?? '');
  const args = folder ? p.arguments.replaceAll(`${folder}\\`, '') : p.arguments;
  return [folder, args].filter(Boolean).join(' · ');
}

/** Ends what's on a port, after asking. Says whether the port is free now. */
export async function endPort(p: OpenPort): Promise<boolean> {
  const name = portName(p);
  const isContainer = p.owner === 'container';
  const others = get(openPorts).filter((o) => o.port !== p.port && o.pid === p.pid && !isContainer).map((o) => o.port);
  const message = isContainer
    ? `Stop the Docker container "${name}"? You can start it again in the Docker tool.`
    : `End "${name}" (PID ${p.pid}) and what it started, to free port ${p.port}?` +
      (p.folder ? `\n\nIt was started in ${p.folder}.` : '') +
      (others.length ? `\n\nIt also listens on ${others.join(', ')}.` : '') +
      '\n\nAnything unsaved in it will be lost.';
  const sure = await confirmAction(message, {
    title: `Port ${p.port}`,
    confirm: isContainer ? 'Stop container' : 'Kill',
    danger: true,
  });
  if (!sure) return false;

  const key = portKey(p);
  endingPorts.update((all) => ({ ...all, [key]: true }));
  try {
    if (isContainer) await invoke('docker_container', { id: p.container, action: 'stop' });
    else await invoke('ports_kill', { port: p.port, pid: p.pid, started: p.started });
    await refreshPorts();
    // Some are watched by another program, which starts them again right away.
    const again = isContainer ? null : get(openPorts).find((o) => o.port === p.port && o.pid !== p.pid && o.owner === 'program');
    if (again) showMessage(`Port ${p.port} is in use again, now by "${portName(again)}" (PID ${again.pid}).`, { title: `Port ${p.port}` });
    return !again;
  } catch (e) {
    await refreshPorts();
    showMessage(String(e), { title: `Port ${p.port}` });
    return false;
  } finally {
    endingPorts.update((all) => ({ ...all, [key]: false }));
  }
}
