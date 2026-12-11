// Docker containers in the palette.
import { derived, type Readable } from 'svelte/store';
import type { Command, Step } from '$lib/stores/commandStore';
import {
  KINDS, changeContainer, docker, logsToShow, openCommandLine, openInSql, refreshDocker, startDocker, type Container,
} from '$lib/stores/dockerStore';
import { hideNotice, showNotice } from '$lib/stores/noticeStore';
import { isSettingsOpen } from '$lib/stores/settingsStore';
import { goTo } from './goTo';

type Action = 'start' | 'stop' | 'restart' | 'logs' | 'sql' | 'cli';

const isOn = ({ state }: Container) => ['running', 'restarting', 'paused'].includes(state);

/** The name is last in the titles, so that the words before it say what will happen. */
const ACTIONS: Record<Action, { title: string; fits: (c: Container) => boolean; keywords?: string; none: string }> = {
  start: { title: 'Start', fits: (c) => !isOn(c), keywords: 'run up', none: 'No containers are stopped.' },
  stop: { title: 'Stop', fits: isOn, keywords: 'down end', none: 'No containers are running.' },
  restart: { title: 'Restart', fits: (c) => c.state === 'running', none: 'No containers are running.' },
  logs: { title: 'Logs of', fits: () => true, keywords: 'output errors', none: 'There are no containers yet.' },
  sql: {
    title: 'Open in SQL:',
    fits: (c) => c.database?.kind === 'postgres' && !!c.database.port && c.state === 'running',
    keywords: 'query tables',
    none: 'No Postgres database is running in Docker.',
  },
  cli: { title: 'Command line of', fits: (c) => !!c.database && c.state === 'running', keywords: 'psql shell terminal', none: 'No database is running in Docker.' },
};

const DOING = { start: ['Starting', 'Started'], stop: ['Stopping', 'Stopped'], restart: ['Restarting', 'Restarted'] };

/** Says what's going on in the corner, as Docker may not be the tool on screen. */
async function change(c: Container, action: 'start' | 'stop' | 'restart') {
  const [doing, done] = DOING[action];
  showNotice({ text: doing, about: c.name }, { stays: true });
  try {
    await changeContainer(c.id, action);
  } catch (e) {
    hideNotice();
    throw e;
  }
  const canOpen = action !== 'stop' && c.database?.kind === 'postgres' && c.database.port;
  showNotice({ text: done, about: c.name, action: canOpen ? { label: 'Open in SQL', run: () => run(c, 'sql') } : undefined });
}

function run(c: Container, action: Action): unknown {
  switch (action) {
    case 'logs':
      logsToShow.set(c.id);
      return goTo('docker');
    case 'sql':
      isSettingsOpen.set(false);
      return openInSql(c, c.database!);
    case 'cli':
      isSettingsOpen.set(false);
      return openCommandLine(c, c.database!);
    default:
      return change(c, action);
  }
}

function command(c: Container, action: Action): Command {
  const { title, keywords = '' } = ACTIONS[action];
  const kind = c.database && KINDS[c.database.kind].label;
  return {
    // By name, as a container that's made anew gets another id.
    id: `container-${action}:${c.name}`,
    title: `${title} ${c.name}`,
    group: 'Docker',
    detail: [kind ? `${kind} ${c.database!.version}` : c.image, c.database?.port && `localhost:${c.database.port}`].filter(Boolean).join(' · '),
    keywords: `container ${kind ? `${kind} database db` : ''} ${c.image} ${c.project ?? ''} ${keywords}`,
    run: () => run(c, action),
  };
}

const startDockerCommand: Command = {
  id: 'docker:start',
  title: 'Start Docker',
  group: 'Docker',
  keywords: 'desktop container database postgres',
  run: async () => {
    showNotice({ text: 'Starting Docker. This can take a minute.' }, { stays: true });
    try {
      await startDocker();
    } catch (e) {
      hideNotice();
      throw e;
    }
    showNotice({ text: 'Docker is running.' });
  },
};

/** Everything that can be done with each container now. For searching, as it's a lot. */
export const containerCommands: Readable<Command[]> = derived(docker, ($docker) => {
  if ($docker?.state === 'stopped') return [startDockerCommand];
  if ($docker?.state !== 'running') return [];
  const actions = Object.keys(ACTIONS) as Action[];
  return $docker.containers.flatMap((c) => actions.filter((action) => ACTIONS[action].fits(c)).map((action) => command(c, action)));
});

function containerStep(title: string, action: Action): Step {
  refreshDocker();
  return {
    title,
    placeholder: 'Which one?',
    list: derived(docker, ($docker) => {
      if (!$docker) return null;
      if ($docker.state === 'missing') return "Docker isn't installed.";
      if ($docker.state === 'error') return $docker.message;
      if ($docker.state === 'stopped') return [startDockerCommand];
      const fitting = $docker.containers.filter(ACTIONS[action].fits);
      // Databases are what's looked for most.
      const sorted = [...fitting.filter((c) => c.database), ...fitting.filter((c) => !c.database)];
      return sorted.length ? sorted.map((c) => command(c, action)) : ACTIONS[action].none;
    }),
  };
}

const step = (action: Action, title: string, keywords: string): Command => ({
  id: `docker:${action}-one`,
  title: `${title}…`,
  group: 'Docker',
  // Not the kinds of databases: those find the containers themselves.
  keywords: `docker ${keywords}`,
  next: () => containerStep(title, action),
});

export const dockerCommands: Command[] = [
  step('start', 'Start a container', 'run'),
  step('stop', 'Stop a container', 'end'),
  step('restart', 'Restart a container', ''),
  step('logs', 'Logs of a container', 'output errors'),
  step('sql', 'Open a container in SQL', 'query'),
  step('cli', 'Command line of a database', 'container psql shell'),
];
