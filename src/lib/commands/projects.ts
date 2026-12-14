// Projects, files and folders: the parts of the palette that are about what's on the disk.
import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import type { Command, Step } from '$lib/stores/commandStore';
import { activeEditorTabId, editorTabs } from '$lib/stores/editorStore';
import { activeTab, fileTabs } from '$lib/stores/fileTabStore';
import { gitTarget } from '$lib/stores/gitStore';
import { openWithApps, openWithItem } from '$lib/stores/openWithStore';
import { pinnedItems } from '$lib/stores/pinnedStore';
import { activeProject, linkToProject, mainFolder, projectOfFolder, projects } from '$lib/stores/projectStore';
import { mainFolderChanged, projectEditor, startNewProject, switchProject } from '$lib/projects/switchProject';
import { explorerRecentFiles, recentFiles } from '$lib/stores/recentFileStore';
import { savedCommands } from '$lib/stores/savedCommandStore';
import { isSettingsOpen } from '$lib/stores/settingsStore';
import { folderInUse, openTerminalIn, paneFolders, runSavedCommand, savedCommandName } from '$lib/stores/terminalStore';
import { currentView } from '$lib/stores/viewStore';
import { openInLastApp, openWithDoubleClickAction } from '../../components/filesystem/hooks/useFileActions';
import { RECYCLE_BIN, folderName, isSamePath, normalizePath, parentPath } from '../../components/filesystem/hooks/fileUtils';
import { goTo } from './goTo';
import { lookedUp } from './lists';

/** Matches ProjectFiles in src-tauri/src/projects.rs. */
type ProjectFiles = { root: string; files: string[]; truncated: boolean };

const OPENED_KEY = 'command-palette-projects';
const MAX_OPENED = 10;
const MAX_RECENT_FILES = 8;
/** Before anything is typed, with the way to another project after them. */
const LISTED_FILES = 30;

/** Projects opened from the palette, newest first. */
export const openedProjects = writable<string[]>(loadOpened());

function loadOpened(): string[] {
  try {
    const saved = JSON.parse(localStorage.getItem(OPENED_KEY) ?? '[]');
    return Array.isArray(saved) ? saved.filter((path) => typeof path === 'string') : [];
  } catch {
    return [];
  }
}

function rememberProject(path: string) {
  openedProjects.update((all) => {
    const next = [path, ...all.filter((other) => !isSamePath(other, path))].slice(0, MAX_OPENED);
    localStorage.setItem(OPENED_KEY, JSON.stringify(next));
    return next;
  });
}

const isFolderPath = (path: string | undefined | null): path is string => !!path && path !== RECYCLE_BIN;

export function showFolder(path: string) {
  goTo('files');
  if (!isSamePath(path, get(activeTab)?.path ?? '')) fileTabs.updateActivePath(path);
}

function openFile(path: string) {
  isSettingsOpen.set(false);
  return openWithDoubleClickAction({ path, name: folderName(path) });
}

// ── Projects ─────────────────────────────────────────────────────────────────

/** What can be done with a project. The first is what pressing Enter again does. */
function projectStep(path: string): Step {
  const name = folderName(path);
  const { last } = get(openWithApps);
  const action = (id: string, title: string, run: () => unknown, keywords = ''): Command => ({
    id: `project-action:${id}`,
    title,
    group: name,
    keywords,
    run: () => {
      rememberProject(path);
      return run();
    },
  });
  const commands: Command[] = [
    action('folder', 'Show its folder', () => showFolder(path), 'file manager open'),
    ...folderProjectActions(path, action),
    {
      id: 'project-action:file',
      title: 'Open a file in it…',
      group: name,
      next: () => {
        rememberProject(path);
        return fileStep([path]);
      },
    },
    action('terminal', 'New terminal in it', () => {
      isSettingsOpen.set(false);
      openTerminalIn(path);
    }, 'shell console'),
    action('git', 'See its changes in Git', () => {
      if (get(gitTarget).follow) fileTabs.updateActivePath(path);
      else gitTarget.set({ follow: false, path });
      goTo('git');
    }, 'diff commits branch'),
    ...(last ? [action('last-app', `Open it in ${last.name}`, () => openInLastApp(path), 'editor ide')] : []),
    action('app', last ? 'Open it in another app…' : 'Open it in an app…', () => openWithItem.set({ path, name, is_dir: true }), 'editor ide code with'),
    ...get(savedCommands)
      .filter((command) => command.folder && isSamePath(command.folder, path))
      .map((command) => action(`saved:${command.id}`, `Run: ${savedCommandName(command)}`, () => {
        goTo('terminal');
        runSavedCommand(command);
      }, command.command)),
  ];
  return { title: name, placeholder: `What to do with ${name}`, list: lookedUp(async () => commands) };
}

export function projectCommand(path: string, group = 'Projects', next: (path: string) => Step = projectStep): Command {
  return {
    id: `project:${normalizePath(path)}`,
    title: folderName(path),
    group,
    detail: parentPath(path),
    keywords: `open project repository folder ${path}`,
    next: () => next(path),
  };
}

/** Folders that say where the user's projects are. */
function knownFolders(): string[] {
  const files = [...get(recentFiles), ...get(explorerRecentFiles), ...get(editorTabs)];
  const folders = [
    ...get(openedProjects),
    ...get(fileTabs).tabs.map((tab) => tab.path),
    ...Object.values(get(paneFolders)),
    ...get(savedCommands).map((command) => command.folder),
    ...get(pinnedItems).filter((item) => item.is_dir).map((item) => item.path),
    get(gitTarget).path,
    ...files.map((file) => file.path && parentPath(file.path)),
  ].filter(isFolderPath);
  return [...new Map(folders.map((path) => [normalizePath(path), path])).values()];
}

/** `next` is what picking one leads to, instead of what can be done with it. */
async function listProjects(next?: (path: string) => Step): Promise<Command[]> {
  const opened = get(openedProjects);
  const found = await invoke<string[]>('find_projects', { folders: knownFolders() });
  const others = found
    .filter((path) => !opened.some((other) => isSamePath(other, path)))
    .sort((a, b) => folderName(a).localeCompare(folderName(b)));
  const projects = [
    ...opened.map((path) => projectCommand(path, 'Opened before', next)),
    ...others.map((path) => projectCommand(path, 'Found on this computer', next)),
  ];
  if (next) return projects;
  return [
    ...projects,
    {
      id: 'project-other',
      title: 'Choose another folder…',
      group: 'Somewhere else',
      keywords: 'browse pick project',
      run: async () => {
        const path = await openDialog({ title: 'Open a project', directory: true });
        if (typeof path !== 'string') return;
        rememberProject(path);
        showFolder(path);
      },
    },
  ];
}

export const openProjectStep = (): Step => ({
  title: 'Open project',
  placeholder: "Type part of a project's name, or a path",
  list: lookedUp(() => listProjects()),
  typed: pathCommands,
});

// ── Saved projects ───────────────────────────────────────────────────────────

/** For a folder: go into the project it's in, link it to the one in use, or start one with it. */
function folderProjectActions(path: string, action: (id: string, title: string, run: () => unknown, keywords?: string) => Command): Command[] {
  const owner = projectOfFolder(path);
  if (owner) return [action('go-into-project', `Go into ${owner.name}`, () => switchProject(owner.id), 'project switch')];
  const current = get(activeProject);
  return [
    ...(current
      ? [
          action('link-to-project', `Link it to ${current.name}`, async () => {
            const hadFolder = !!mainFolder(current);
            await linkToProject(current.id, 'folder', path);
            if (!hadFolder) await mainFolderChanged();
          }, 'project add folder'),
        ]
      : []),
    action('new-project', 'Start a new project with it', () => startNewProject(folderName(path), [path]), 'project make create'),
  ];
}

/** The projects made in the app, to go into, and the way out of them. */
export const switchProjectStep = (): Step => ({
  title: 'Switch project',
  placeholder: 'Which project?',
  list: lookedUp(async () => {
    const current = get(activeProject);
    const saved: Command[] = get(projects).map((project) => ({
      id: `switch-project:${project.id}`,
      title: project.name,
      group: 'Projects',
      detail: mainFolder(project),
      keywords: mainFolder(project) ?? '',
      shortcut: project.id === current?.id ? 'In use' : undefined,
      run: () => switchProject(project.id),
    }));
    return [
      ...saved,
      ...(current
        ? [
            { id: 'switch-project:edit', title: `Change ${current.name}…`, group: current.name, keywords: 'edit rename folders links delete', run: () => projectEditor.set({ mode: 'edit', id: current.id }) },
            { id: 'switch-project:none', title: `Leave ${current.name}`, group: current.name, keywords: 'no project exit none', run: () => switchProject(null) },
          ]
        : []),
      {
        id: 'switch-project:new',
        title: 'New project…',
        group: 'New',
        keywords: 'add create make start',
        run: () => projectEditor.set({ mode: 'new' }),
      },
      {
        id: 'switch-project:from-found',
        title: 'New project with a repository on this computer…',
        group: 'New',
        keywords: 'add create make git found folder',
        next: () => ({
          title: 'New project',
          placeholder: 'Which repository?',
          list: lookedUp(async () => {
            const found = await invoke<string[]>('find_projects', { folders: knownFolders() });
            return found
              .sort((a, b) => folderName(a).localeCompare(folderName(b)))
              .map((path) => ({
                id: `new-project:${normalizePath(path)}`,
                title: folderName(path),
                group: 'Found on this computer',
                detail: parentPath(path),
                keywords: path,
                run: () => startNewProject(folderName(path), [path]),
              }));
          }),
        }),
      },
    ];
  }),
});

// ── Files ────────────────────────────────────────────────────────────────────

/** The folders of what's being worked on now. The first one in a project counts. */
function foldersHere(): string[] {
  const view = get(currentView);
  const file = get(editorTabs).find((tab) => tab.id === get(activeEditorTabId))?.path;
  const target = get(gitTarget);
  const fromTool =
    view === 'terminal' ? get(folderInUse) : view === 'editor' ? file && parentPath(file) : view === 'git' && !target.follow ? target.path : null;
  return [fromTool, get(activeTab)?.path].filter(isFolderPath);
}

function fileCommand(path: string, group: string, detail: string, keywords = path): Command {
  return { id: `file:${normalizePath(path)}`, title: folderName(path), group, detail, keywords, run: () => openFile(path) };
}

function recentFileCommands(): Command[] {
  const recent = [...get(recentFiles), ...get(explorerRecentFiles)].sort((a, b) => b.lastOpened - a.lastOpened);
  const paths = [...new Map(recent.map(({ path }) => [normalizePath(path), path])).values()];
  return paths.slice(0, MAX_RECENT_FILES).map((path) => fileCommand(path, 'Recent', parentPath(path)));
}

/** Files of a project, or of the one that's being worked on if none is given. */
export function fileStep(folders = foldersHere()): Step {
  const title = writable('Open file');
  const elsewhere: Command = {
    id: 'file-elsewhere',
    title: 'Look in another project…',
    group: 'Somewhere else',
    keywords: 'folder',
    next: () => ({
      title: 'Open file',
      placeholder: 'In which project?',
      list: lookedUp(() => listProjects((path) => {
        rememberProject(path);
        return fileStep([path]);
      })),
    }),
  };
  return {
    title,
    placeholder: "Type part of a file's name or folder, or a whole path",
    typed: pathCommands,
    list: lookedUp(async () => {
      const recent = recentFileCommands();
      const found = folders.length ? await invoke<ProjectFiles>('project_files', { folders }).catch((e) => {
        console.error('Could not list files:', e);
        return null;
      }) : null;
      if (!found) return [...recent, elsewhere];
      const name = folderName(found.root);
      title.set(`Open file in ${name}`);
      const root = found.root.replace(/[\\/]+$/, '');
      const group = found.truncated ? `${name} (too many files to list them all)` : name;
      const shown = new Set(recent.map((command) => command.id));
      // The shortest first, so that of those that fit as well, the closest match is on top.
      const files = found.files
        .sort((a, b) => a.length - b.length)
        .map((file) => fileCommand(`${root}\\${file.replaceAll('/', '\\')}`, group, file.slice(0, Math.max(0, file.lastIndexOf('/'))), file))
        .filter((command) => !shown.has(command.id));
      return [...recent, ...files.slice(0, LISTED_FILES), elsewhere, ...files.slice(LISTED_FILES)];
    }),
  };
}

// ── Paths ────────────────────────────────────────────────────────────────────

/** For when a whole path is typed or pasted, of a file or a folder. */
export function pathCommands(text: string): Command[] {
  const path = text.trim().replace(/^"(.*)"$/, '$1');
  if (!/^([a-z]:[\\/]|\\\\[^\\]+\\[^\\]+)/i.test(path)) return [];
  return [{ id: 'path', title: `Open ${path}`, group: 'File Manager', run: () => openPath(path.replaceAll('/', '\\')) }];
}

async function openPath(path: string) {
  const isFolder = await invoke('read_directory', { path }).then(() => true, () => false);
  if (isFolder) {
    showFolder(path);
    return;
  }
  const name = folderName(path).toLowerCase();
  const beside = await invoke<{ name: string }[]>('read_directory', { path: parentPath(path) }).catch(() => []);
  if (!beside.some((file) => file.name.toLowerCase() === name)) throw `There's nothing at ${path}.`;
  await openFile(path);
}
