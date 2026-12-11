import data from './fileIconData.json';
import map from './fileIconMap.json';

export type IconTheme = 'material' | 'minimal' | 'none';
export type FileIconData = { body: string; viewBox?: string };

const icons: Record<string, FileIconData> = data;
const folders: Record<string, string> = map.folders;
const fileNames: Record<string, string> = map.fileNames;
const extensions: Record<string, string> = map.extensions;

function fileIconName(name: string): string {
  const lower = name.toLowerCase();
  if (fileNames[lower]) return fileNames[lower];
  if (lower.startsWith('.env.')) return fileNames['.env'];
  if (lower.startsWith('dockerfile.')) return fileNames.dockerfile;
  // Longest ending first, so "a.test.ts" is a test before it's TypeScript.
  // A leading dot is part of the name, so ".bashrc" has no extension.
  const parts = lower.split('.');
  for (let i = 1; i < parts.length; i++) {
    if (i === 1 && parts[0] === '') continue;
    const icon = extensions[parts.slice(i).join('.')];
    if (icon) return icon;
  }
  return 'file';
}

/**
 * The icon for a file or folder, following the "Icon Theme" setting, or null for no icon.
 * Set `light` on light backgrounds, for the icons that have a version made for them.
 */
export function fileIcon(
  file: { name: string; isDir?: boolean; open?: boolean },
  theme: IconTheme,
  light = false
): FileIconData | null {
  if (theme === 'none') return null;
  let name: string;
  if (file.isDir) {
    const base = theme === 'material' ? folders[file.name.toLowerCase()] ?? 'folder' : 'folder';
    name = file.open ? `${base}-open` : base;
  } else {
    name = theme === 'material' ? fileIconName(file.name) : 'file';
  }
  return (light && icons[`${name}-light`]) || icons[name];
}
