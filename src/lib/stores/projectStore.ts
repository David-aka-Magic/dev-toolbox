// Projects: a name, and links to what belongs to it, kept in projects.db (see
// src-tauri/src/project_db.rs). A project isn't a folder of its own: it ties together
// folders, and later Gantt projects, Vault nodes, snippets, connections and containers,
// which all stay where they are. While one is active, the tools start in its main folder
// and put its things first, and everything else is still there.
//
// This store imports nothing of the tools', so that they can ask it for the project's
// folder without import loops. What switching does to the tools is in
// $lib/projects/switchProject.

import { derived, get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';

/** What a project can link to. Folders for now; the others come with their tools. */
export type LinkKind = 'folder' | 'gantt' | 'vault-node' | 'snippet' | 'sql' | 'container' | 'log' | 'command';

export interface ProjectLink {
  id: string;
  kind: LinkKind;
  /** A folder's path, or the id of what's linked. */
  target: string;
  /** What to call it when the target isn't enough, like a Gantt project's name. */
  label: string;
  /** The main one of its kind, like the folder the tools start in. */
  main: boolean;
  /**
   * For a folder this computer has its own path for: the path the project has on
   * other computers. `target` is then this computer's path. null otherwise.
   */
  shared_target: string | null;
  /** For a folder: it isn't on this computer, at `target`. */
  missing: boolean;
}

export interface Project {
  id: string;
  name: string;
  created: number;
  links: ProjectLink[];
}

const ACTIVE_KEY = 'active-project';
/**
 * The active project's main folder, kept for the moments before projects.db has been
 * read, like the first file tab when the app opens.
 */
const FOLDER_KEY = 'active-project-folder';
/** Where projects were kept before projects.db, to be moved there once. */
const OLD_KEY = 'projects';

export const projects = writable<Project[]>([]);
export const projectsLoaded = writable(false);

/** Which project is active, or null for none: the app as it is without projects. */
export const activeProjectId = writable<string | null>(localStorage.getItem(ACTIVE_KEY));
activeProjectId.subscribe((id) => {
  if (id) localStorage.setItem(ACTIVE_KEY, id);
  else localStorage.removeItem(ACTIVE_KEY);
});

export const activeProject = derived([projects, activeProjectId], ([$projects, $id]) => $projects.find((p) => p.id === $id) ?? null);

/** Set when the active project's main folder can't be found, so that nothing starts there. */
export const mainFolderMissing = writable(false);

export const mainFolder = (project: Project | null | undefined): string | undefined =>
  project?.links.find((l) => l.kind === 'folder' && l.main)?.target;

export const linksOf = (project: Project | null | undefined, kind: LinkKind): ProjectLink[] =>
  project?.links.filter((l) => l.kind === kind) ?? [];

/** The active project's main folder, for a tool that's about to start somewhere. */
export function projectFolder(): string | undefined {
  if (get(mainFolderMissing)) return undefined;
  if (get(projectsLoaded)) return mainFolder(get(activeProject));
  return (get(activeProjectId) && localStorage.getItem(FOLDER_KEY)) || undefined;
}

// Keep the copy of the main folder up to date.
activeProject.subscribe((project) => {
  if (!get(projectsLoaded)) return;
  const folder = mainFolder(project);
  if (folder) localStorage.setItem(FOLDER_KEY, folder);
  else localStorage.removeItem(FOLDER_KEY);
});

/** What the active project links to, by kind: the targets, for a tool to put first. */
export const projectLinks = derived(activeProject, ($project) => {
  const byKind = new Map<LinkKind, Set<string>>();
  for (const link of $project?.links ?? []) {
    if (!byKind.has(link.kind)) byKind.set(link.kind, new Set());
    byKind.get(link.kind)!.add(link.target);
  }
  return {
    has: (kind: LinkKind, target: string) => byKind.get(kind)?.has(target) ?? false,
    /** The main one of a kind, or the first if none is marked. */
    main: (kind: LinkKind) => {
      const links = linksOf($project, kind);
      return (links.find((l) => l.main) ?? links[0])?.target;
    },
  };
});

/** Those the active project links to first, keeping the order within each part. */
export function linkedFirst<T>(items: T[], kind: LinkKind, target: (item: T) => string): T[] {
  const links = get(projectLinks);
  return [...items.filter((i) => links.has(kind, target(i))), ...items.filter((i) => !links.has(kind, target(i)))];
}

/** Links something to the active project, or unlinks it if it is. Gives back whether it's linked now. */
export async function toggleProjectLink(kind: LinkKind, target: string, label = ''): Promise<boolean> {
  const project = get(activeProject);
  if (!project) return false;
  const link = project.links.find((l) => l.kind === kind && l.target === target);
  if (link) {
    await unlinkFromProject(link.id);
    return false;
  }
  await linkToProject(project.id, kind, target, label);
  return true;
}

/** Takes something away from every project, as when it's deleted. For a Vault node, the nodes in it go too. */
export async function forgetLinkedTarget(kind: LinkKind, target: string): Promise<void> {
  await invoke('project_forget', { kind, target });
  await refreshProjects();
}

/** Something linked was renamed or moved, so its links follow. For a Vault node, the nodes in it follow too. */
export async function retargetLinks(kind: LinkKind, old: string, target: string): Promise<void> {
  await invoke('project_retarget', { kind, old, new: target });
  await refreshProjects();
}

/** The last part of a path. */
export function folderName(path: string): string {
  return path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
}

const pathKey = (p: string) => p.replace(/[\\/]+$/, '').replaceAll('/', '\\').toLowerCase();

/** A project that has this folder, if there is one. */
export function projectOfFolder(folder: string): Project | undefined {
  return get(projects).find((p) => p.links.some((l) => l.kind === 'folder' && pathKey(l.target) === pathKey(folder)));
}

export async function refreshProjects(): Promise<void> {
  const list = await invoke<Project[]>('projects_list');
  projects.set(list);
  projectsLoaded.set(true);
  // A project removed elsewhere, or a database that's been replaced.
  const id = get(activeProjectId);
  if (id && !list.some((p) => p.id === id)) activeProjectId.set(null);
  // projects.db says whether each folder is here, so a change from another
  // computer, or a folder chosen for this one, is noticed without checking again.
  const main = list.find((p) => p.id === get(activeProjectId))?.links.find((l) => l.kind === 'folder' && l.main);
  mainFolderMissing.set(!!main?.missing);
}

export async function createProject(name: string): Promise<string> {
  const id = await invoke<string>('project_create', { name });
  await refreshProjects();
  return id;
}

export async function renameProject(id: string, name: string): Promise<void> {
  await invoke('project_rename', { id, name });
  await refreshProjects();
}

/** Removes the project and its links. What it linked to stays as it is. */
export async function deleteProject(id: string): Promise<void> {
  await invoke('project_delete', { id });
  await refreshProjects();
}

export async function linkToProject(projectId: string, kind: LinkKind, target: string, label = ''): Promise<string> {
  const id = await invoke<string>('project_link', { projectId, kind, target, label });
  await refreshProjects();
  return id;
}

export async function unlinkFromProject(linkId: string): Promise<void> {
  await invoke('project_unlink', { linkId });
  await refreshProjects();
}

/**
 * Points a folder link at another path on this computer only, such as where the
 * folder is here when other computers keep it somewhere else. null goes back to
 * the path the project has everywhere. The path here never syncs.
 */
export async function setLocalPath(linkId: string, path: string | null): Promise<void> {
  await invoke('project_set_local_path', { linkId, path });
  await refreshProjects();
}

export async function setMainLink(linkId: string): Promise<void> {
  await invoke('project_set_main', { linkId });
  await refreshProjects();
}

/** Projects made before projects.db were each a folder; they become a project linked to it. */
async function moveOldProjects(): Promise<void> {
  const raw = localStorage.getItem(OLD_KEY);
  if (!raw) return;
  try {
    const old = JSON.parse(raw);
    if (Array.isArray(old)) {
      for (const p of old) {
        if (typeof p?.name !== 'string' || typeof p?.folder !== 'string') continue;
        const id = await invoke<string>('project_create', { name: p.name || folderName(p.folder) });
        await invoke('project_link', { projectId: id, kind: 'folder', target: p.folder, label: '' });
        if (p.id === get(activeProjectId)) activeProjectId.set(id);
      }
    }
    localStorage.removeItem(OLD_KEY);
  } catch (e) {
    console.error('Could not move the old projects:', e);
  }
}

if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
  moveOldProjects()
    .then(refreshProjects)
    .catch((e) => console.error('Could not load projects:', e));
}
