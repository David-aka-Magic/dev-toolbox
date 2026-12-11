import { writable } from 'svelte/store';
import type { ViewMode, SortField, SortDirection } from './viewModeStore';

export interface NavItem {
  id: string;
  label: string;
  icon: string;
  visible: boolean;
}

interface Settings {
  // General / Appearance
  globalFontFamily: string;
  closeToTray: boolean;
  /** A soft sound when a pop-up asks or says something. */
  popupSound: boolean;
  /** Whether the setup window, for installing FFmpeg, has been closed. */
  setupSeen: boolean;

  // Terminal Settings
  termFontSize: number;
  termCursorStyle: 'block' | 'underline' | 'bar';
  termShellPath: string;
  
  // Editor Settings
  editorFontSize: number;
  editorTabSize: string;
  editorWordWrap: 'off' | 'on' | 'wordWrapColumn';
  editorShowLineNumbers: boolean;
  editorAutoSave: boolean;
  editorAutoSaveInterval: number;
  
  // File Manager Settings
  fileShowHidden: boolean;
  fileDefaultView: ViewMode;
  fileDefaultSortField: SortField;
  fileDefaultSortDirection: SortDirection;
  fileShowExtensions: boolean;
  fileDoubleClickAction: 'open' | 'preview' | 'editor';
  fileIconTheme: 'material' | 'minimal' | 'none';
  fileGridIconSize: number;
  fileShowFolderSize: boolean;
  fileShowGitStatus: boolean;
  fileFolderSizeThreshold: number;
  fileDefaultStartPath: string;
  fileRememberLastPath: boolean;
  
  // Thumbnails & Previews
  fileThumbnailSize: number;
  fileMaxConcurrentThumbnails: number;
  fileEnableVideoPreview: boolean;
  fileVideoPreviewDuration: number;
  fileVideoPreviewResolution: number;
  fileUseHardwareAccel: boolean;
  fileVideoAutoplay: boolean;
  fileVideoMaxPlaying: number;
  fileThumbnailCacheSize: number;

  // API Tester Settings
  apiDefaultTimeout: number;
  apiFollowRedirects: boolean;
  apiDefaultContentType: 'application/json' | 'text/plain' | 'application/x-www-form-urlencoded';
  apiMaxHistoryItems: number;
  apiAutoFormatJson: boolean;
  apiSaveToHistory: boolean;

  // Media Player Settings
  mediaScreenshotPath: string;
  mediaDefaultVolume: number;

  // Planner / Notifications
  plannerNotificationsEnabled: boolean;
  plannerNotifyMinutesBefore: number;

  // Gantt Chart Settings
  ganttDefaultZoom: 'days' | 'weeks' | 'months';
  ganttShowWeekends: boolean;
  ganttDefaultTaskColor: string;
  ganttDefaultTaskDuration: number;
  ganttShowProgressBars: boolean;
  ganttSnapToGrid: boolean;
  ganttRowHeight: 24 | 32 | 36 | 40;

  // Vault. Empty means the Vault folder in Documents.
  vaultPath: string;
  vaultRunPressEnter: boolean;
  /** Zip the vault once a day, when it has changed. */
  vaultBackups: boolean;
  /** How many days of backups to keep. 0 keeps them all. */
  vaultBackupDays: number;
  /** Where backups go. Empty means the Vault Backups folder in Documents. */
  vaultBackupPath: string;

  // Sticky Notes
  notesFontFamily: string;
  notesFontSize: number;
  notesDefaultSize: 'small' | 'medium' | 'large';
  /** A note color, or 'rotate' to go through them in turn. */
  notesDefaultColor: string;
  notesTilt: boolean;
  notesPressEnter: boolean;

  // Toolbar / Navigation
  navItems: NavItem[];
}

const defaultSettings: Settings = {
  // General / Appearance
  globalFontFamily: 'Segoe UI',
  closeToTray: true,
  popupSound: true,
  setupSeen: false,

  // Terminal
  termFontSize: 14,
  termCursorStyle: 'block',
  termShellPath: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
  
  // Editor
  editorFontSize: 14,
  editorTabSize: '2',
  editorWordWrap: 'off',
  editorShowLineNumbers: true,
  editorAutoSave: true,
  editorAutoSaveInterval: 3,
  
  // File Manager
  fileShowHidden: false,
  fileDefaultView: 'grid',
  fileDefaultSortField: 'name',
  fileDefaultSortDirection: 'asc',
  fileShowExtensions: true,
  fileDoubleClickAction: 'open',
  fileIconTheme: 'material',
  fileGridIconSize: 48,
  fileShowFolderSize: false,
  fileShowGitStatus: true,
  fileFolderSizeThreshold: 1000,
  fileDefaultStartPath: 'C:\\',
  fileRememberLastPath: true,
  
  // Thumbnails & Previews
  fileThumbnailSize: 48,
  fileMaxConcurrentThumbnails: 5,
  fileEnableVideoPreview: true,
  fileVideoPreviewDuration: 3,
  fileVideoPreviewResolution: 160,
  fileUseHardwareAccel: true,
  fileVideoAutoplay: false,
  fileVideoMaxPlaying: 30,
  fileThumbnailCacheSize: 500,

  // API Tester
  apiDefaultTimeout: 30000,
  apiFollowRedirects: true,
  apiDefaultContentType: 'application/json',
  apiMaxHistoryItems: 50,
  apiAutoFormatJson: true,
  apiSaveToHistory: true,

  // Media Player
  mediaScreenshotPath: '',
  mediaDefaultVolume: 1.0,

  // Planner / Notifications
  plannerNotificationsEnabled: true,
  plannerNotifyMinutesBefore: 5,

  // Gantt Chart
  ganttDefaultZoom: 'weeks',
  ganttShowWeekends: true,
  ganttDefaultTaskColor: '#3b82f6',
  ganttDefaultTaskDuration: 7,
  ganttShowProgressBars: true,
  ganttSnapToGrid: true,
  ganttRowHeight: 36,

  // Vault
  vaultPath: '',
  vaultRunPressEnter: false,
  vaultBackups: true,
  vaultBackupDays: 30,
  vaultBackupPath: '',

  // Sticky Notes
  notesFontFamily: 'Segoe Print',
  notesFontSize: 14,
  notesDefaultSize: 'small',
  notesDefaultColor: 'rotate',
  notesTilt: true,
  notesPressEnter: false,

  // Toolbar / Navigation
  navItems: [
    { id: 'terminal', label: 'Terminal', icon: 'terminal', visible: true },
    { id: 'files', label: 'File Manager', icon: 'folder', visible: true },
    { id: 'editor', label: 'Editor', icon: 'code', visible: true },
    { id: 'planner', label: 'Planner', icon: 'calendar', visible: true },
    { id: 'vault', label: 'Vault', icon: 'vault', visible: true },
    { id: 'notes', label: 'Sticky Notes', icon: 'notes', visible: true },
    { id: 'gantt', label: 'Gantt Chart', icon: 'gantt', visible: true },
    { id: 'api', label: 'API Tester', icon: 'api', visible: true },
    { id: 'sql', label: 'SQL', icon: 'sql', visible: true },
    { id: 'docker', label: 'Docker', icon: 'docker', visible: true },
    { id: 'git', label: 'Git', icon: 'git', visible: true },
    { id: 'system', label: 'System Monitor', icon: 'system', visible: true },
    { id: 'utils', label: 'Dev Utilities', icon: 'utils', visible: true },
  ],
};

const stored = localStorage.getItem('app-settings');
let initial = stored ? { ...defaultSettings, ...JSON.parse(stored) } : defaultSettings;

// Ensure any nav items added since the user's last session are present.
if (stored) {
  const knownIds = new Set(initial.navItems.map((it: NavItem) => it.id));
  const missing = defaultSettings.navItems.filter(it => !knownIds.has(it.id));
  if (missing.length > 0) {
    initial = { ...initial, navItems: [...initial.navItems, ...missing] };
  }
}

export const settings = writable<Settings>(initial);
export const isSettingsOpen = writable(false);
/** A section of Settings that's been asked for, for it to scroll to. */
export const settingsSection = writable<string | null>(null);

settings.subscribe((val) => {
  if (typeof window !== 'undefined') {
    localStorage.setItem('app-settings', JSON.stringify(val));
  }
});

// Settings are changed in the main window, and pop-out windows should follow along.
// This fires only for changes made by other windows, so it can't set off a loop.
if (typeof window !== 'undefined') {
  window.addEventListener('storage', (e) => {
    if (e.key === 'app-settings' && e.newValue) settings.set(JSON.parse(e.newValue));
  });
}
