import { get, writable } from 'svelte/store';
import { Channel, invoke } from '@tauri-apps/api/core';
import {
  rememberForThisRun, saveConnection, savePassword, sqlConnections, sqlToOpen, testConnection,
  type SqlConnection,
} from './sqlStore';
import { sendCommandToTerminal } from './terminalStore';
import { currentView } from './viewStore';
import { activeProject, forgetLinkedTarget, linkToProject } from './projectStore';

export type KindId = 'postgres' | 'mysql' | 'mariadb' | 'mongo' | 'redis';

export type Database = {
  kind: KindId;
  version: string;
  /** Null when it can only be reached by other containers. */
  port: number | null;
  user: string;
  /** Null when it isn't known. */
  password: string | null;
  database: string;
};

export type Container = {
  id: string;
  name: string;
  image: string;
  state: string;
  health: string | null;
  exitCode: number;
  startedAt: string;
  /** On this computer and in the container. */
  ports: [number, number][];
  project: string | null;
  volumes: string[];
  database: Database | null;
};

export type Overview =
  | { state: 'missing' }
  | { state: 'stopped' }
  | { state: 'running'; containers: Container[] }
  | { state: 'error'; message: string };

export type KeptData = { volume: string; kind: string; version: string };

export type NewDatabase = {
  kind: KindId;
  version: string;
  name: string;
  port: number;
  user: string;
  password: string;
  database: string;
};

export type Progress = { step: 'downloading'; done: number; total: number } | { step: 'creating' };

/** A database that's being made, or that couldn't be. */
export type Pending = { request: NewDatabase; progress: Progress | null; cancelling: boolean; error: string };

export const KINDS: Record<KindId, { label: string; short: string; color: string; port: number; versions: string[]; user: string }> = {
  postgres: { label: 'Postgres', short: 'Pg', color: '#336791', port: 5432, versions: ['18', '17', '16', '15'], user: 'postgres' },
  mysql: { label: 'MySQL', short: 'My', color: '#00758f', port: 3306, versions: ['8.4', '9', '8.0'], user: 'root' },
  mariadb: { label: 'MariaDB', short: 'Ma', color: '#a05a3c', port: 3306, versions: ['11.8', '11.4', '10.11'], user: 'root' },
  mongo: { label: 'MongoDB', short: 'Mo', color: '#2f8f46', port: 27017, versions: ['8.0', '7.0'], user: 'root' },
  redis: { label: 'Redis', short: 'Re', color: '#b93a2c', port: 6379, versions: ['8', '7'], user: '' },
};

/** Null until it's been looked at. */
export const docker = writable<Overview | null>(null);
export const pendingDatabases = writable<Pending[]>([]);
/** The id of a container whose logs something has asked for. The Docker tool takes it from here. */
export const logsToShow = writable<string | null>(null);

let refreshing: Promise<void> | null = null;

/** Sees what there is now. Asking again while it's looking waits for that same look. */
export function refreshDocker(): Promise<void> {
  refreshing ??= invoke<Overview>('docker_overview')
    .catch((e): Overview => ({ state: 'error', message: String(e) }))
    .then((overview) => docker.set(overview))
    .finally(() => (refreshing = null));
  return refreshing;
}

/** For after a change, which a look that was already going on may have missed. */
async function refreshAfterChange() {
  await refreshing;
  await refreshDocker();
}

async function change(command: string, args?: Record<string, unknown>) {
  try {
    await invoke<void>(command, args);
  } finally {
    await refreshAfterChange();
  }
}

export const startDocker = () => change('docker_start_desktop');
export const stopDocker = () => change('docker_stop_desktop');
export const changeContainer = (id: string, action: 'start' | 'stop' | 'restart') => change('docker_container', { id, action });
export const deleteContainer = (id: string, deleteData: boolean) => change('docker_delete', { id, deleteData });
export const containerLogs = (id: string) => invoke<string>('docker_logs', { id });
export const keptData = () => invoke<KeptData[]>('docker_kept_data');

export const containers = () => {
  const now = get(docker);
  return now?.state === 'running' ? now.containers : [];
};

/** A port for a new database that nothing uses, not even a container that's stopped now. */
export const freePort = (kind: KindId) =>
  invoke<number>('docker_free_port', {
    from: KINDS[kind].port,
    taken: [
      ...containers().flatMap((c) => c.ports.map(([outside]) => outside)),
      ...get(pendingDatabases).map((p) => p.request.port),
    ],
  });

export const dismissPending = (name: string) =>
  pendingDatabases.update((all) => all.filter((p) => p.request.name !== name));

/** Makes a database, and shows how far it is in `pendingDatabases` meanwhile. */
export async function createDatabase(request: NewDatabase) {
  const update = (changes: Partial<Pending>) =>
    pendingDatabases.update((all) => all.map((p) => (p.request.name === request.name ? { ...p, ...changes } : p)));
  dismissPending(request.name);
  pendingDatabases.update((all) => [...all, { request, progress: null, cancelling: false, error: '' }]);

  const progress = new Channel<Progress>();
  progress.onmessage = (step) => update({ progress: step });
  try {
    // Asked for in a project: it's that project's.
    const inProject = get(activeProject);
    await invoke<void>('docker_create_database', { request, progress });
    if (inProject) {
      linkToProject(inProject.id, 'container', request.name, request.name).catch((e) => console.error('Could not link the container:', e));
    }
    await refreshAfterChange();
    dismissPending(request.name);
  } catch (e) {
    if (e === 'cancelled') dismissPending(request.name);
    else update({ error: String(e), progress: null });
    await refreshAfterChange();
  }
}

export function cancelCreate(name: string) {
  pendingDatabases.update((all) => all.map((p) => (p.request.name === name ? { ...p, cancelling: true } : p)));
  invoke('docker_cancel_create', { name });
}

/** How a container is doing, in a few words. */
export function statusOf(c: Container): { text: string; tone: 'good' | 'busy' | 'bad' | 'off' } {
  switch (c.state) {
    case 'running':
      if (c.health === 'starting') return { text: 'Starting…', tone: 'busy' };
      if (c.health === 'unhealthy') return { text: "Running, but it isn't answering", tone: 'bad' };
      return { text: `Running for ${timeSince(c.startedAt)}`, tone: 'good' };
    case 'restarting':
      return { text: 'Keeps restarting. Its logs say why', tone: 'bad' };
    case 'paused':
      return { text: 'Paused', tone: 'off' };
    case 'created':
      return { text: 'Never started', tone: 'off' };
    default:
      // The others are what's left when it's told to stop, or when Docker or the computer is.
      if ([0, 137, 143, 255].includes(c.exitCode)) return { text: 'Stopped', tone: 'off' };
      return { text: `Stopped by an error (${c.exitCode}). Its logs say more`, tone: 'bad' };
  }
}

function timeSince(time: string): string {
  const minutes = Math.floor((Date.now() - new Date(time).getTime()) / 60_000);
  const count = (n: number, unit: string) => `${n} ${unit}${n === 1 ? '' : 's'}`;
  if (!(minutes >= 1)) return 'less than a minute';
  if (minutes < 60) return count(minutes, 'minute');
  if (minutes < 60 * 24) return count(Math.floor(minutes / 60), 'hour');
  return count(Math.floor(minutes / 60 / 24), 'day');
}

/** The address apps connect with, or null when part of it isn't known. */
export function connectionUrl(db: Database): string | null {
  if (!db.port || db.password === null) return null;
  const { user, password } = db;
  const login = user || password ? `${encodeURIComponent(user)}${password ? `:${encodeURIComponent(password)}` : ''}@` : '';
  const scheme = { postgres: 'postgresql', mysql: 'mysql', mariadb: 'mysql', mongo: 'mongodb', redis: 'redis' }[db.kind];
  const address = `${scheme}://${login}localhost:${db.port}/${encodeURIComponent(db.database)}`;
  // Where MongoDB keeps the user it starts with.
  return db.kind === 'mongo' && user ? `${address}?authSource=admin` : address;
}

/** Opens a database's own command line, in a new terminal tab. */
export function openCommandLine(c: Container, db: Database) {
  // Only those with other characters need quotes, and not every shell takes the same ones.
  const isPlain = (text: string) => /^[\w.-]*$/.test(text);
  const quote = (text: string) => (isPlain(text) ? text : `'${text.replaceAll("'", "''")}'`);
  const [user, database] = [quote(db.user), quote(db.database)];
  const command = {
    postgres: `psql -U ${user} -d ${database}`,
    mysql: `mysql -u ${user}${db.password === '' ? '' : ' -p'} ${database}`,
    mariadb: `mariadb -u ${user}${db.password === '' ? '' : ' -p'} ${database}`,
    mongo: db.user ? `mongosh ${database} -u ${user} --authenticationDatabase admin` : `mongosh ${database}`,
    redis: db.password === '' ? 'redis-cli' : 'redis-cli --askpass',
  }[db.kind];
  // With quotes, it's left to the user to see that it's right and press Enter.
  sendCommandToTerminal(`docker exec -it ${c.name} ${command}`.trim(), isPlain(db.user) && isPlain(db.database));
  currentView.set('terminal');
}

/** Opens a Postgres database in the SQL tool, as a connection that's saved there. */
export async function openInSql(c: Container, db: Database) {
  if (!db.port) return;
  const saved = get(sqlConnections).find(
    (s) => ['localhost', '127.0.0.1'].includes(s.host) && s.port === db.port && s.user === db.user && s.database === db.database
  );
  const connection: SqlConnection = saved ?? {
    id: crypto.randomUUID(),
    name: c.name,
    host: 'localhost',
    port: db.port,
    database: db.database,
    user: db.user,
    requireSsl: false,
  };
  // The password of a saved one stays, unless only the container's works. It's another one
  // when the database was made anew, or when it was changed after the container was made.
  const works = (password?: string) => testConnection(connection, password).then(() => true, () => false);
  if (db.password && (!saved || (!(await works()) && (await works(db.password))))) {
    await savePassword(connection.id, db.password);
    rememberForThisRun(connection.id, null);
  }
  if (!saved) saveConnection(connection);
  sqlToOpen.set(connection);
  currentView.set('sql');
}
