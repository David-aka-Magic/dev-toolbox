// What going into a project, or out of one, does to the tools. New terminal tabs, new file
// tabs and the Editor's file pickers ask projectStore for the main folder themselves; this
// is for what changes at the moment of switching.

import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  activeProject,
  activeProjectId,
  createProject,
  folderName,
  linkToProject,
  linksOf,
  mainFolder,
  mainFolderMissing,
  projects,
  projectsLoaded,
  setLocalPath,
  type Project,
  type ProjectLink,
} from '$lib/stores/projectStore';
import { activeTab, fileTabs } from '$lib/stores/fileTabStore';
import { gitTarget, type GitPanelTarget } from '$lib/stores/gitStore';
import { currentProject as currentGantt, loadProjectData } from '$lib/stores/ganttStore';
import { showNotice } from '$lib/stores/noticeStore';
import { isInsidePath, isSamePath } from '../../components/filesystem/hooks/fileUtils';

/** The project window, for a new project or to change one. */
export const projectEditor = writable<{ mode: 'new' } | { mode: 'edit'; id: string } | null>(null);

/** What Git looked at before going into a project, to go back to when leaving them. */
const GIT_BEFORE_KEY = 'git-target-before-project';

const folderExists = (folder: string) =>
  invoke('get_file_info', { path: folder }).then(
    () => true,
    () => false,
  );

/** Whether the project's main folder is there. Without one, there's nothing to check. */
async function checkMainFolder(project: Project | null): Promise<boolean> {
  const folder = mainFolder(project);
  const missing = !!folder && !(await folderExists(folder));
  mainFolderMissing.set(missing);
  return !missing;
}

/** Go into a project, or out of them all with null. */
export async function switchProject(id: string | null): Promise<void> {
  const before = get(activeProject);
  const project = id ? (get(projects).find((p) => p.id === id) ?? null) : null;
  if (id && !project) return;

  if (!before && project) localStorage.setItem(GIT_BEFORE_KEY, JSON.stringify(get(gitTarget)));
  activeProjectId.set(project?.id ?? null);
  const found = await checkMainFolder(project);

  if (project) {
    applyFolder(project, found);
    openGantt(project);
    showNotice({ text: 'Now in ', about: project.name });
  } else if (before) {
    gitTarget.set(gitBefore());
    localStorage.removeItem(GIT_BEFORE_KEY);
    showNotice({ text: 'Left ', about: before.name });
  }
}

/** Points the File Manager and Git at the project's main folder, if it has one that's there. */
function applyFolder(project: Project, found: boolean) {
  const folder = mainFolder(project);
  if (!folder) {
    // Git shouldn't stay on another project's repository.
    gitTarget.set(gitBefore());
    return;
  }
  if (!found) {
    showNotice({ text: `The main folder of ${project.name} can't be found: `, about: folder, failed: true });
    return;
  }
  gitTarget.set({ follow: false, path: folder });
  const shown = get(activeTab)?.path ?? '';
  if (!isSamePath(shown, folder) && !isInsidePath(shown, folder)) fileTabs.updateActivePath(folder);
}

/** The Gantt tool shows the project's main chart, if it has one. */
function openGantt(project: Project) {
  const links = linksOf(project, 'gantt');
  const chart = (links.find((l) => l.main) ?? links[0])?.target;
  if (!chart || get(currentGantt)?.id === chart) return;
  loadProjectData(chart).catch((e) => console.error('Could not open the Gantt project:', e));
}

/** The active project's main folder was changed, so the tools follow it. */
export async function mainFolderChanged(): Promise<void> {
  const project = get(activeProject);
  if (project) applyFolder(project, await checkMainFolder(project));
}

function gitBefore(): GitPanelTarget {
  try {
    const saved = JSON.parse(localStorage.getItem(GIT_BEFORE_KEY) ?? '');
    if (typeof saved?.follow === 'boolean' && typeof saved?.path === 'string') return saved;
  } catch {
    // Nothing saved: follow the File Manager, as Git does to start with.
  }
  return { follow: true, path: '' };
}

/** Makes a project, links the folders it's given, and goes into it. */
export async function startNewProject(name: string, folders: string[] = []): Promise<string> {
  const id = await createProject(name);
  for (const folder of folders) await linkToProject(id, 'folder', folder);
  await switchProject(id);
  return id;
}

/** Asks for a folder, for linking to a project. */
export async function pickFolder(title = 'Choose a folder to link to the project'): Promise<string | null> {
  const folder = await openDialog({ title, directory: true });
  return typeof folder === 'string' ? folder : null;
}

/** Whether the tools have to move because this link of the active project changed. */
const isActiveMain = (link: ProjectLink) => link.main && !!get(activeProject)?.links.some((l) => l.id === link.id);

/**
 * Asks where a linked folder is on this computer, for one that's somewhere else
 * here than on the project's other computers. Gives back whether one was chosen.
 */
export async function locateFolder(link: ProjectLink): Promise<boolean> {
  const shared = link.shared_target ?? link.target;
  const folder = await pickFolder(`Where is ${folderName(shared)} on this computer?`);
  if (!folder) return false;
  await setLocalPath(link.id, folder);
  if (isActiveMain(link)) await mainFolderChanged();
  return true;
}

/** Goes back to the path the project has on every computer. */
export async function useSharedPath(link: ProjectLink): Promise<void> {
  await setLocalPath(link.id, null);
  if (isActiveMain(link)) await mainFolderChanged();
}

// When the app opens in a project, check its main folder is still there before anything starts in it.
const stop = projectsLoaded.subscribe((loaded) => {
  if (!loaded) return;
  queueMicrotask(() => stop());
  checkMainFolder(get(activeProject));
});
