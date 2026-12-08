/**
 * Pure utility functions for file operations
 * No state, just helpers
 */

// Image extensions to show as thumbnails
export const imageExtensions = ['jpg', 'jpeg', 'png', 'gif', 'bmp', 'webp', 'svg', 'ico'];

// Video extensions - show icon, don't load
export const videoExtensions = ['mp4', 'webm', 'ogg', 'mov', 'avi', 'mkv', 'm4v'];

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

/** True if `child` is somewhere inside `parent` (not equal to it). */
export function isInsidePath(child: string, parent: string): boolean {
  if (!child || !parent) return false;
  return normalizePath(child).startsWith(normalizePath(parent) + '\\');
}

const detailedIcons: Record<string, string> = {
  'txt': '📄', 'md': '📝', 'pdf': '📕',
  'doc': '📘', 'docx': '📘', 'xls': '📗', 'xlsx': '📗',
  'jpg': '🖼️', 'jpeg': '🖼️', 'png': '🖼️', 'gif': '🖼️', 'webp': '🖼️', 'svg': '🖼️',
  'mp4': '🎬', 'mkv': '🎬', 'avi': '🎬', 'mov': '🎬', 'webm': '🎬',
  'mp3': '🎵', 'wav': '🎵', 'flac': '🎵', 'ogg': '🎵',
  'zip': '📦', 'rar': '📦', '7z': '📦', 'tar': '📦', 'gz': '📦',
  'js': '📜', 'ts': '📜', 'py': '🐍', 'rs': '🦀', 'go': '🔵',
  'html': '🌐', 'css': '🎨', 'json': '📋', 'xml': '📋', 'yaml': '📋',
  'exe': '⚙️', 'msi': '⚙️', 'dll': '⚙️',
};

export type IconTheme = 'material' | 'minimal' | 'none';

/**
 * Icon for a file or folder, following the "Icon Theme" setting:
 * - material: a different icon per file type
 * - minimal:  just a folder or a page
 * - none:     no icon
 */
export function getFileIcon(file: { name: string; is_dir: boolean }, theme: IconTheme): string {
  if (theme === 'none') return '';
  if (file.is_dir) return '📁';
  if (theme === 'minimal') return '📄';
  const ext = file.name.split('.').pop()?.toLowerCase() || '';
  return detailedIcons[ext] || '📄';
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