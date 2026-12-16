import { writable } from 'svelte/store';
import type { ViewMode, SortField, SortDirection } from './viewModeStore';

/** How often an item is backed up automatically. */
export type BackupEvery = 'daily' | 'weekly' | 'off';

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

  // Time Tracker
  /** Ask about time the computer sat idle this long while a timer ran, in minutes. 0 never asks. */
  timeIdleMinutes: number;
  /** Tell you with a Windows notification when a focus time is up. */
  timeFocusNotifications: boolean;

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

  // Backups
  /** Make automatic backups at all. */
  dataBackups: boolean;
  /** How often each item is backed up automatically, by its id in BACKUP_ITEMS. */
  backupSchedule: Record<string, BackupEvery>;
  /** How many days of automatic backups to keep. 0 keeps them all. */
  dataBackupDays: number;
  /** Where automatic backups go. Empty means the Dev Toolkit Backups folder in Documents. */
  dataBackupPath: string;

  // Team server
  /** The team server this computer signs in to, as `http://host:port`. Empty for none. The sign-in itself is in Credential Manager. */
  teamServerUrl: string;
  /** A Windows notification when someone assigns you a task in a shared Gantt chart. The notice in the app shows either way. */
  teamAssignedNotifications: boolean;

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

  // Time Tracker
  timeIdleMinutes: 10,
  timeFocusNotifications: true,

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
  dataBackups: true,
  backupSchedule: {
    vault: 'daily',
    gantt: 'daily',
    planner: 'daily',
    saved: 'daily',
    projects: 'daily',
    notes: 'daily',
    settings: 'weekly',
  },
  dataBackupDays: 30,
  dataBackupPath: '',

  // Team server
  teamServerUrl: '',
  teamAssignedNotifications: true,

  // Sticky Notes
  notesFontFamily: 'Segoe Print',
  notesFontSize: 14,
  notesDefaultSize: 'small',
  notesDefaultColor: 'rotate',
  notesTilt: true,
  notesPressEnter: false,

  // Toolbar / Navigation
  navItems: [
    { id: 'project', label: 'Project', icon: 'project', visible: true },
    { id: 'terminal', label: 'Terminal', icon: 'terminal', visible: true },
    { id: 'files', label: 'File Manager', icon: 'folder', visible: true },
    { id: 'editor', label: 'Editor', icon: 'code', visible: true },
    { id: 'planner', label: 'Planner', icon: 'calendar', visible: true },
    { id: 'time', label: 'Time Tracker', icon: 'clock', visible: true },
    { id: 'vault', label: 'Vault', icon: 'vault', visible: true },
    { id: 'notes', label: 'Sticky Notes', icon: 'notes', visible: true },
    { id: 'gantt', label: 'Gantt Chart', icon: 'gantt', visible: true },
    { id: 'snippets', label: 'Snippets', icon: 'snippets', visible: true },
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

// Items added to backups since are on their usual schedule. The Vault had backups of its
// own before; if those were turned off, its backups start off too.
const savedSettings = stored ? JSON.parse(stored) : {};
initial = { ...initial, backupSchedule: { ...defaultSettings.backupSchedule, ...savedSettings.backupSchedule } };
if (!savedSettings.backupSchedule && savedSettings.vaultBackups === false) {
  initial = { ...initial, backupSchedule: { ...initial.backupSchedule, vault: 'off' } };
}

// Ensure any nav items added since the user's last session are present, and that the ones
// taken away since are gone.
/** Tools that were in the side bar once and have moved: the Log Viewer is in Dev Utilities. */
const MOVED_NAV_ITEMS = new Set(['logs']);
if (stored) {
  initial = { ...initial, navItems: initial.navItems.filter((it: NavItem) => !MOVED_NAV_ITEMS.has(it.id)) };
  const knownIds = new Set(initial.navItems.map((it: NavItem) => it.id));
  const missing = defaultSettings.navItems.filter(it => !knownIds.has(it.id));
  if (missing.length > 0) {
    // Each goes where it is by default: after the one before it, or first.
    const items: NavItem[] = [...initial.navItems];
    for (const item of missing) {
      const at = defaultSettings.navItems.indexOf(item);
      const before = defaultSettings.navItems.slice(0, at).reverse().find(it => items.some(i => i.id === it.id));
      items.splice(before ? items.findIndex(i => i.id === before.id) + 1 : 0, 0, item);
    }
    initial = { ...initial, navItems: items };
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
