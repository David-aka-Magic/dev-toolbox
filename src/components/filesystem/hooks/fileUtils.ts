/**
 * Pure utility functions for file operations
 * No state, just helpers
 */

// Image extensions to show as thumbnails
export const imageExtensions = ['jpg', 'jpeg', 'png', 'gif', 'bmp', 'webp', 'svg', 'ico'];

// Video extensions - show icon, don't load
export const videoExtensions = ['mp4', 'webm', 'ogg', 'mov', 'avi', 'mkv', 'm4v'];

// Sound files the audio player opens
export const audioExtensions = ['mp3', 'wav', 'flac', 'm4a'];

/**
 * Where a tab is when it shows the Recycle Bin, which isn't a folder. It's Windows' own
 * name for it, and can't be mistaken for a path.
 */
export const RECYCLE_BIN = 'shell:RecycleBinFolder';

/** The name to show for the folder at a path: its last part, or "C:" for a drive. */
export function folderName(path: string): string {
  if (path === RECYCLE_BIN) return 'Recycle Bin';
  return path.split(/[\\/]/).filter(Boolean).pop() || 'Drive';
}

/**
 * Cross-platform path joining
 */
export function joinPath(base: string, name: string): string {
  base = base.replace(/[/\\]$/, '');
  const separator = base.includes('/') ? '/' : '\\';
  return `${base}${separator}${name}`;
}

/**
 * Normalize a Windows path for comparison: lowercase, backslashes,
 * no trailing separator ("C:\\Users\\" and "c:/users" both become "c:\\users").
 */
export function normalizePath(p: string): string {
  return p.toLowerCase().replace(/\//g, '\\').replace(/\\+$/, '');
}

/** True if both paths point to the same folder. */
export function isSamePath(a: string, b: string): boolean {
  if (!a || !b) return false;
  return normalizePath(a) === normalizePath(b);
}

/** Whether to show something from read_directory, following the "Show Hidden Files" setting. */
export function isShown(file: { hidden?: boolean }, showHidden: boolean): boolean {
  return showHidden || !file.hidden;
}

/** The folder that something is in. */
export function parentPath(path: string): string {
  const i = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/'));
  if (i < 0) return path;
  const parent = path.slice(0, i);
  return parent.endsWith(':') ? parent + '\\' : parent;
}

/** True if `child` is somewhere inside `parent` (not equal to it). */
export function isInsidePath(child: string, parent: string): boolean {
  if (!child || !parent) return false;
  return normalizePath(child).startsWith(normalizePath(parent) + '\\');
}

/**
 * Name to show for a file, following the "Show File Extensions" setting.
 * Folders and dot-files (like ".gitignore") always show their full name.
 */
export function getDisplayName(file: { name: string; is_dir: boolean }, showExtensions: boolean): string {
  if (showExtensions || file.is_dir) return file.name;
  const dot = file.name.lastIndexOf('.');
  return dot > 0 ? file.name.slice(0, dot) : file.name;
}

/**
 * Check if a file is an image based on extension
 */
export function isImageFile(filename: string): boolean {
  const ext = filename.split('.').pop()?.toLowerCase();
  return ext ? imageExtensions.includes(ext) : false;
}

/**
 * Check if a file is a video based on extension
 */
export function isVideoFile(filename: string): boolean {
  const ext = filename.split('.').pop()?.toLowerCase();
  return ext ? videoExtensions.includes(ext) : false;
}

/**
 * Check if a file is a sound file based on extension
 */
export function isAudioFile(filename: string): boolean {
  const ext = filename.split('.').pop()?.toLowerCase();
  return ext ? audioExtensions.includes(ext) : false;
}

export function isPdfFile(filename: string): boolean {
  return /\.pdf$/i.test(filename);
}

/** A file's size to show, such as "1.4 MB". */
export function formatFileSize(bytes: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = bytes < 1 ? 0 : Math.min(units.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  return `${parseFloat((bytes / 1024 ** i).toFixed(1))} ${units[i]}`;
}

/**
 * Get MIME type for an image file
 */
export function getImageMimeType(filename: string): string {
  const ext = filename.split('.').pop()?.toLowerCase();
  return ext === 'svg' ? 'image/svg+xml' : `image/${ext}`;
}

/**
 * Calculate grid columns based on container width
 */
export function calculateGridColumns(containerWidth: number, itemWidth: number = 100): number {
  return Math.floor(containerWidth / itemWidth);
}