// The queries run on each SQL connection, and the ones marked as favorites. They go by the
// connection's id, so they stay with it when it's renamed or edited.
import { get, writable } from 'svelte/store';

export type SqlHistoryEntry = {
  id: string;
  sql: string;
  /** The database it was last run on, as a connection can open several. */
  database: string;
  /** When it was last run, in ms since 1970. */
  ranAt: number;
  elapsedMs: number | null;
  /** Rows returned or changed by its last statement. Null if it had none, or went wrong. */
  rows: number | null;
  /** What went wrong the last time, if anything. */
  error: string | null;
  /** When it was made a favorite, or null if it isn't one. */
  favoriteAt: number | null;
  /** A name for a favorite, or '' to show its SQL. */
  name: string;
};

export type SqlRun = Pick<SqlHistoryEntry, 'sql' | 'database' | 'elapsedMs' | 'rows' | 'error'>;

const KEY_PREFIX = 'sql-history:';
const MAX_ENTRIES = 200;
// The app's settings share this storage and it isn't large, so a pasted dump can't fill it.
const MAX_QUERY_LENGTH = 20_000;
const MAX_TOTAL_LENGTH = 200_000;

/** Each connection's queries, last run first. Filled in as connections are opened. */
export const sqlHistory = writable<Record<string, SqlHistoryEntry[]>>({});

function read(connectionId: string): SqlHistoryEntry[] {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY_PREFIX + connectionId) ?? '[]');
    return Array.isArray(saved) ? saved.filter((entry) => typeof entry?.id === 'string' && typeof entry.sql === 'string') : [];
  } catch {
    return [];
  }
}

export function loadSqlHistory(connectionId: string) {
  if (get(sqlHistory)[connectionId]) return;
  sqlHistory.update((all) => ({ ...all, [connectionId]: read(connectionId) }));
}

function change(connectionId: string, edit: (entries: SqlHistoryEntry[]) => SqlHistoryEntry[]) {
  const entries = edit(get(sqlHistory)[connectionId] ?? read(connectionId));
  // Saved first, so that what's on screen is never something that will be gone next time.
  localStorage.setItem(KEY_PREFIX + connectionId, JSON.stringify(entries));
  sqlHistory.update((all) => ({ ...all, [connectionId]: entries }));
}

/** The oldest go once there are too many or they take up too much. Favorites always stay. */
function trim(entries: SqlHistoryEntry[]): SqlHistoryEntry[] {
  let count = 0;
  let length = 0;
  return entries.filter((entry) => {
    if (entry.favoriteAt !== null) return true;
    count += 1;
    length += entry.sql.length;
    return count <= MAX_ENTRIES && length <= MAX_TOTAL_LENGTH;
  });
}

/** Whether a query sets a login's password, which shouldn't be left lying around in a list. */
const setsPassword = (sql: string) => /\bpassword\s+(?:e?'|\$)/i.test(sql);

/** Adds a query that was run. One that's there already moves to the top instead. */
export function recordSqlRun(connectionId: string, run: SqlRun) {
  const sql = run.sql.trim();
  if (!sql || sql.length > MAX_QUERY_LENGTH || setsPassword(sql)) return;
  change(connectionId, (entries) => {
    const before = entries.find((entry) => entry.sql === sql && entry.database === run.database);
    const entry: SqlHistoryEntry = {
      id: before?.id ?? crypto.randomUUID(),
      favoriteAt: before?.favoriteAt ?? null,
      name: before?.name ?? '',
      ...run,
      sql,
      ranAt: Date.now(),
    };
    return trim([entry, ...entries.filter((other) => other !== before)]);
  });
}

const editEntry = (connectionId: string, id: string, values: Partial<SqlHistoryEntry>) =>
  change(connectionId, (entries) => entries.map((entry) => (entry.id === id ? { ...entry, ...values } : entry)));

export const setSqlFavorite = (connectionId: string, id: string, favorite: boolean) =>
  editEntry(connectionId, id, { favoriteAt: favorite ? Date.now() : null });

export const nameSqlFavorite = (connectionId: string, id: string, name: string) => editEntry(connectionId, id, { name: name.trim() });

export const removeSqlEntry = (connectionId: string, id: string) =>
  change(connectionId, (entries) => entries.filter((entry) => entry.id !== id));

/** Forgets everything but the favorites. */
export const clearSqlHistory = (connectionId: string) =>
  change(connectionId, (entries) => entries.filter((entry) => entry.favoriteAt !== null));

/** For when the connection itself is deleted. */
export function deleteSqlHistory(connectionId: string) {
  localStorage.removeItem(KEY_PREFIX + connectionId);
  sqlHistory.update(({ [connectionId]: _gone, ...rest }) => rest);
}

/** Whether a query could change or remove things, so it's worth asking before running it from a list. */
export function changesData(sql: string): boolean {
  const code = sql
    .replace(/--[^\n]*/g, ' ')
    .replace(/\/\*[\s\S]*?\*\//g, ' ')
    .replace(/'(?:[^']|'')*'/g, "''")
    .replace(/"(?:[^"]|"")*"/g, '""');
  return /\b(?:insert|update|delete|merge|truncate|drop|alter|create|grant|revoke|call|do|copy)\b/i.test(code);
}
