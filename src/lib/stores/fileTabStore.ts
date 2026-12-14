import { writable, derived, get } from 'svelte/store';
import { settings } from './settingsStore';
import { projectFolder } from './projectStore';
import { RECYCLE_BIN, folderName, isInsidePath, isSamePath, parentPath } from '../../components/filesystem/hooks/fileUtils';

interface FileTab {
    id: string;
    path: string;
    name: string;
    history: string[];
    historyIndex: number;
    refreshCounter?: number;
}

interface FileTabState {
    tabs: FileTab[];
    activeId: string;
}

function saveLastPath(path: string) {
    // The app shouldn't open at the Recycle Bin next time.
    if (path !== RECYCLE_BIN) localStorage.setItem('lastFilePath', path);
}

/**
 * Where the file manager starts (and where new tabs open), from the
 * "Start Location" settings: the last visited folder, or a fixed default.
 * In a project, it's the project's folder, or the last one visited in it.
 */
function getStartPath(): string {
    const project = projectFolder();
    if (project) {
        const last = localStorage.getItem('lastFilePath');
        return last && (isSamePath(last, project) || isInsidePath(last, project)) ? last : project;
    }
    const s = get(settings);
    const fallback = s.fileDefaultStartPath?.trim() || 'C:\\';
    if (s.fileRememberLastPath) {
        return localStorage.getItem('lastFilePath') || fallback;
    }
    return fallback;
}

function createFileTabStore() {
    const initialPath = getStartPath();
    const initialTab: FileTab = {
        id: crypto.randomUUID(),
        path: initialPath,
        name: folderName(initialPath),
        history: [initialPath],
        historyIndex: 0,
        refreshCounter: 0
    };

    const { subscribe, set, update } = writable<FileTabState>({
        tabs: [initialTab],
        activeId: initialTab.id
    });

    /** Changes where tabs are, and have been, when folders themselves have moved. */
    function follow(newPathOf: (path: string) => string) {
        update(state => {
            const tabs = state.tabs.map(tab => {
                const path = newPathOf(tab.path);
                const history = tab.history.map(newPathOf);
                if (path === tab.path) return { ...tab, history };
                if (tab.id === state.activeId) saveLastPath(path);
                return { ...tab, history, path, name: folderName(path) };
            });
            return { ...state, tabs };
        });
    }

    return {
        subscribe,

        addTab: (path?: string) => update(state => {
            const newPath = path || getStartPath();
            const newTab: FileTab = {
                id: crypto.randomUUID(),
                path: newPath,
                name: folderName(newPath),
                history: [newPath],
                historyIndex: 0,
                refreshCounter: 0
            };
            return {
                tabs: [...state.tabs, newTab],
                activeId: newTab.id
            };
        }),

        closeTab: (id: string) => update(state => {
            const remaining = state.tabs.filter(t => t.id !== id);
            let newActiveId = state.activeId;
            if (id === state.activeId) {
                newActiveId = remaining[remaining.length - 1].id;
            }
            return { tabs: remaining, activeId: newActiveId };
        }),

        setActive: (id: string) => update(state => ({ ...state, activeId: id })),

        updateActivePath: (newPath: string) => update(state => {
            saveLastPath(newPath);
            
            return {
                ...state,
                tabs: state.tabs.map(tab => {
                    if (tab.id === state.activeId) {
                        const newHistory = tab.history.slice(0, tab.historyIndex + 1);
                        newHistory.push(newPath);
                        return { 
                            ...tab, 
                            path: newPath, 
                            name: folderName(newPath), 
                            history: newHistory,
                            historyIndex: newHistory.length - 1
                        };
                    }
                    return tab;
                })
            };
        }),

        /** A folder was renamed: tabs in it stay in it. */
        renamed: (oldPath: string, newPath: string) =>
            follow(path =>
                isSamePath(path, oldPath) ? newPath : isInsidePath(path, oldPath) ? newPath + path.slice(oldPath.length) : path
            ),

        /** A folder was deleted: tabs in it go to the folder it was in. */
        deleted: (gone: string) =>
            follow(path => (isSamePath(path, gone) || isInsidePath(path, gone) ? parentPath(gone) : path)),

        refreshCurrentPath: () => update(state => {
            return {
                ...state,
                tabs: state.tabs.map(tab => {
                    if (tab.id === state.activeId) {
                        return { 
                            ...tab,
                            refreshCounter: (tab.refreshCounter || 0) + 1
                        };
                    }
                    return tab;
                })
            };
        }),

        renameTab: (id: string, newName: string) => update(state => ({
            ...state,
            tabs: state.tabs.map(t => t.id === id ? { ...t, name: newName } : t)
        })),

        goBack: () => update(state => {
            return {
                ...state,
                tabs: state.tabs.map(tab => {
                    if (tab.id === state.activeId && tab.historyIndex > 0) {
                        const newIndex = tab.historyIndex - 1;
                        const newPath = tab.history[newIndex];
                        saveLastPath(newPath);
                        return {
                            ...tab,
                            historyIndex: newIndex,
                            path: newPath,
                            name: folderName(newPath)
                        };
                    }
                    return tab;
                })
            };
        }),

        goForward: () => update(state => {
            return {
                ...state,
                tabs: state.tabs.map(tab => {
                    if (tab.id === state.activeId && tab.historyIndex < tab.history.length - 1) {
                        const newIndex = tab.historyIndex + 1;
                        const newPath = tab.history[newIndex];
                        saveLastPath(newPath);
                        return {
                            ...tab,
                            historyIndex: newIndex,
                            path: newPath,
                            name: folderName(newPath)
                        };
                    }
                    return tab;
                })
            };
        }),

        canGoBack: () => {
            const state = get({ subscribe });
            const activeTab = state.tabs.find(t => t.id === state.activeId);
            return activeTab ? activeTab.historyIndex > 0 : false;
        },

        canGoForward: () => {
            const state = get({ subscribe });
            const activeTab = state.tabs.find(t => t.id === state.activeId);
            return activeTab ? activeTab.historyIndex < activeTab.history.length - 1 : false;
        }
    };
}

export const fileTabs = createFileTabStore();

/** The path of something to select once the file manager shows its folder. */
export const fileToShow = writable<string | null>(null);

export const activeTab = derived(fileTabs, $store => 
    $store.tabs.find(t => t.id === $store.activeId)
);