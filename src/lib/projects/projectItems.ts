// What a project can link to in each tool, by kind: what there is to link, what to call it,
// how to link it from inside the tool, and how to open it there. Shared by the Project page
// and the project window, so that both say the same thing.

import { derived, get } from 'svelte/store';
import type { LinkKind } from '$lib/stores/projectStore';
import { projects as ganttProjects, loadProjectData, loadProjects as loadGanttProjects } from '$lib/stores/ganttStore';
import { ensureVaultLoaded, vaultNodeToShow, vaultNodes } from '$lib/stores/vaultStore';
import { SNIPPET_LANGUAGES, snippetToOpen, snippets } from '$lib/stores/snippetStore';
import { sqlConnections, sqlToOpen } from '$lib/stores/sqlStore';
import { docker, refreshDocker } from '$lib/stores/dockerStore';
import { fileTabs } from '$lib/stores/fileTabStore';
import { openLogFile, openLogs, recentLogFiles, showLogViewer } from '$lib/stores/logStore';
import { savedCommands } from '$lib/stores/savedCommandStore';
import { runSavedCommand, savedCommandName } from '$lib/stores/terminalStore';
import { goTo } from '$lib/commands/goTo';

export type ItemKind = Exclude<LinkKind, 'folder'>;

export type LinkOption = { target: string; name: string; detail?: string };

export type LinkSection = {
  kind: ItemKind;
  title: string;
  /** The tool it's in, as the side bar calls it. */
  tool: string;
  view: string;
  /** How to link one from inside its tool. */
  how: string;
  empty: string;
  options: LinkOption[];
  /** Whether what's there could be read, so that a link to something missing really is gone. */
  known: boolean;
};

export const linkSections = derived(
  [ganttProjects, vaultNodes, snippets, sqlConnections, docker, recentLogFiles, openLogs, savedCommands],
  ([$gantt, $nodes, $snippets, $sql, $docker, $recentLogs, $openLogs, $commands]): LinkSection[] => {
    const running = $docker?.state === 'running';
    const logFiles = [...new Set([...$openLogs.filter((l) => l.kind === 'file').map((l) => l.target), ...$recentLogs])];
    return [
      {
        kind: 'gantt',
        title: 'Gantt charts',
        tool: 'Gantt Chart',
        view: 'gantt',
        how: 'Use the link button on a chart in the Gantt project list. Going into the project opens its first chart.',
        empty: 'No Gantt charts yet.',
        options: $gantt.map((p) => ({ target: p.id, name: p.name })),
        known: true,
      },
      {
        kind: 'vault-node',
        title: 'Vault nodes',
        tool: 'Vault',
        view: 'vault',
        how: 'Right-click a node in the Vault and pick "Add to" the project. Its nodes are listed above the tree.',
        empty: 'No nodes in the Vault yet.',
        options: $nodes.map((n) => ({ target: n, name: n.split('/').pop() || n, detail: n.includes('/') ? n : undefined })),
        known: true,
      },
      {
        kind: 'snippet',
        title: 'Snippets',
        tool: 'Snippets',
        view: 'snippets',
        how: 'Use the "+ project" button at the top of a snippet. New snippets made in the project are added to it.',
        empty: 'No snippets yet.',
        options: $snippets.map((s) => ({
          target: s.id,
          name: s.title.trim() || 'Untitled snippet',
          detail: SNIPPET_LANGUAGES.find((l) => l.id === s.language)?.label,
        })),
        known: true,
      },
      {
        kind: 'sql',
        title: 'Database connections',
        tool: 'SQL',
        view: 'sql',
        how: 'Use the "+ Project" button on a connection in the SQL tool. New connections made in the project are added to it.',
        empty: 'No SQL connections yet.',
        options: $sql.map((c) => ({ target: c.id, name: c.name, detail: `${c.host}:${c.port}/${c.database}` })),
        known: true,
      },
      {
        kind: 'container',
        title: 'Docker containers',
        tool: 'Docker',
        view: 'docker',
        how: 'Use the link button on a container card in the Docker tool. Databases made in the project are added to it.',
        empty: running ? 'No containers yet.' : "Docker isn't running, so its containers can't be listed.",
        options: (running ? $docker.containers : []).map((c) => ({ target: c.name, name: c.name, detail: `${c.image} · ${c.state}` })),
        known: running,
      },
      {
        kind: 'command',
        title: 'Saved commands',
        tool: 'Terminal',
        view: 'terminal',
        how: 'Right-click a saved command beside the terminal and pick "Add to" the project. New commands made in the project are added to it, and in a shared project they are shared with it.',
        empty: 'No saved commands yet.',
        options: $commands.map((c) => ({ target: c.id, name: savedCommandName(c), detail: c.name ? c.command : undefined })),
        known: true,
      },
      {
        kind: 'log',
        title: 'Log files',
        tool: 'Log Viewer (in Dev Utilities)',
        view: 'utils',
        how: 'Use the "+ Project" button at the bottom of a log file in the Log Viewer. They are listed first when you open a log.',
        empty: 'No log files opened yet.',
        options: logFiles.map((path) => ({ target: path, name: path.split(/[\\/]/).pop() || path, detail: path })),
        // Files aren't looked for, so one that's gone still shows.
        known: false,
      },
    ];
  },
);

/** Reads what there is to link in each tool, for when it hasn't been read yet. */
export function readLinkables() {
  loadGanttProjects().catch(() => {});
  ensureVaultLoaded().catch(() => {});
  refreshDocker();
}

/** Opens a linked thing in its tool. */
export function openLinked(kind: LinkKind, target: string) {
  switch (kind) {
    case 'folder':
      fileTabs.updateActivePath(target);
      goTo('files');
      return;
    case 'gantt':
      loadProjectData(target).catch((e) => console.error('Could not open the Gantt chart:', e));
      goTo('gantt');
      return;
    case 'vault-node':
      vaultNodeToShow.set(target);
      goTo('vault');
      return;
    case 'snippet':
      snippetToOpen.set(target);
      goTo('snippets');
      return;
    case 'sql': {
      const connection = get(sqlConnections).find((c) => c.id === target);
      if (connection) sqlToOpen.set(connection);
      goTo('sql');
      return;
    }
    case 'container':
      goTo('docker');
      return;
    case 'log':
      openLogFile(target).catch((e) => console.error('Could not open the log:', e));
      showLogViewer();
      return;
    case 'command': {
      const command = get(savedCommands).find((c) => c.id === target);
      goTo('terminal');
      if (command) void runSavedCommand(command);
      return;
    }
  }
}
