import { get, writable } from 'svelte/store';
import { invoke } from '@tauri-apps/api/core';
import { savedList } from '$lib/data/savedList';
import { deleteSqlHistory } from '$lib/stores/sqlHistoryStore';
import { activeProject, forgetLinkedTarget, linkToProject } from '$lib/stores/projectStore';

/** A saved connection. Its password, if remembered, is in Windows Credential Manager. */
export type SqlConnection = {
  id: string;
  name: string;
  host: string;
  port: number;
  database: string;
  user: string;
  requireSsl: boolean;
};

export type SqlCell = string | null;

export type StatementResult = {
  columns: string[] | null;
  rows: SqlCell[][];
  affected: number;
  truncated: boolean;
};

export type QueryOutcome = { results: StatementResult[]; elapsedMs: number };
export type TableEntry = { schema: string; name: string; kind: string };
export type ColumnInfo = {
  name: string;
  dataType: string;
  nullable: boolean;
  defaultValue: string | null;
  primaryKey: boolean;
};

export type RowKey = Record<string, SqlCell>;
export type TableChanges = {
  updates: { key: RowKey; set: Record<string, SqlCell> }[];
  inserts: Record<string, SqlCell>[];
  deletes: RowKey[];
};

const STORAGE_KEY = 'sql-connections';

const isConnection = (c: unknown): c is SqlConnection =>
  typeof (c as SqlConnection)?.id === 'string' && typeof (c as SqlConnection).host === 'string';

export const sqlConnections = savedList<SqlConnection>('sql-connection', {
  legacy: { key: STORAGE_KEY, read: (saved) => (Array.isArray(saved) ? saved.filter(isConnection) : []) },
});

/** A connection that another tool wants opened. */
export const sqlToOpen = writable<SqlConnection | null>(null);

// Passwords entered without "remember" last until the app closes.
const passwordsThisRun = new Map<string, string>();

export function rememberForThisRun(connectionId: string, password: string | null) {
  if (password) passwordsThisRun.set(connectionId, password);
  else passwordsThisRun.delete(connectionId);
}

function connectArgs(connection: SqlConnection, database: string, password?: string) {
  return {
    connectionId: connection.id,
    host: connection.host,
    port: connection.port,
    database,
    user: connection.user,
    requireSsl: connection.requireSsl,
    password: password || passwordsThisRun.get(connection.id) || null,
  };
}

export function saveConnection(connection: SqlConnection) {
  // A new one made in a project is that project's.
  const inProject = get(activeProject);
  if (inProject && !get(sqlConnections).some((c) => c.id === connection.id)) {
    linkToProject(inProject.id, 'sql', connection.id, connection.name).catch((e) => console.error('Could not link the connection:', e));
  }
  sqlConnections.update((all) =>
    all.some((c) => c.id === connection.id)
      ? all.map((c) => (c.id === connection.id ? connection : c))
      : [...all, connection]
  );
}

export async function deleteConnection(id: string) {
  rememberForThisRun(id, null);
  await forgetPassword(id);
  sqlConnections.set(get(sqlConnections).filter((c) => c.id !== id));
  deleteSqlHistory(id);
  forgetLinkedTarget('sql', id).catch((e) => console.error('Could not unlink the connection:', e));
}

export const savePassword = (connectionId: string, password: string) =>
  invoke<void>('sql_save_password', { connectionId, password });
export const forgetPassword = (connectionId: string) => invoke<void>('sql_forget_password', { connectionId });

export const testConnection = (connection: SqlConnection, password?: string) =>
  invoke<string>('sql_test_connection', { args: connectArgs(connection, connection.database, password) });
export const connect = (connection: SqlConnection, database: string) =>
  invoke<string>('sql_connect', { args: connectArgs(connection, database) });
export const disconnect = (sessionId: string) => invoke<void>('sql_disconnect', { sessionId });

export const listDatabases = (sessionId: string) => invoke<string[]>('sql_list_databases', { sessionId });
export const listTables = (sessionId: string) => invoke<TableEntry[]>('sql_list_tables', { sessionId });
export const tableColumns = (sessionId: string, schema: string, table: string) =>
  invoke<ColumnInfo[]>('sql_table_columns', { sessionId, schema, table });
export const fetchRows = (
  sessionId: string,
  schema: string,
  table: string,
  filter: string,
  order: { column: string; descending: boolean } | null,
  limit: number,
  offset: number
) => invoke<SqlCell[][]>('sql_fetch_rows', { sessionId, schema, table, filter, order, limit, offset });
export const countRows = (sessionId: string, schema: string, table: string, filter: string) =>
  invoke<number>('sql_count_rows', { sessionId, schema, table, filter });
export const applyChanges = (sessionId: string, schema: string, table: string, changes: TableChanges) =>
  invoke<void>('sql_apply_changes', { sessionId, schema, table, changes });
export const runQuery = (sessionId: string, sql: string) => invoke<QueryOutcome>('sql_run_query', { sessionId, sql });
export const cancelQuery = (sessionId: string) => invoke<void>('sql_cancel_query', { sessionId });
