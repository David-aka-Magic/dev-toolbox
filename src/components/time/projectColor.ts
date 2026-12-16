/**
 * Colors for what entries are for in the Time Tracker. Projects have no color of their own,
 * so each gets one from its key (see forKey), as does each name typed in.
 */
const COLORS = ['#3b82f6', '#10b981', '#f59e0b', '#8b5cf6', '#ec4899', '#06b6d4', '#f97316', '#84cc16', '#ef4444', '#14b8a6'];
const NO_PROJECT = '#71717a';

export function projectColor(key: string | null): string {
  if (!key) return NO_PROJECT;
  let hash = 0;
  for (const ch of key) hash = (hash * 31 + ch.charCodeAt(0)) | 0;
  return COLORS[Math.abs(hash) % COLORS.length];
}
