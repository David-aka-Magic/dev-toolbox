// The commands that are there whatever tool is on screen. Those that need a tool's own
// parts are in that tool, which registers them.
import { derived, get, readable, type Readable } from 'svelte/store';
import { DEV_UTILITIES } from '$lib/devutils/tools';
import { apiStore, type ApiRequest } from '$lib/stores/apiStore';
import type { Command, Step } from '$lib/stores/commandStore';
import { openDay } from '$lib/stores/dailyNoteStore';
import { environments } from '$lib/stores/environmentStore';
import { loadProjectData, loadProjects } from '$lib/stores/ganttStore';
import { showNotice } from '$lib/stores/noticeStore';
import { pinnedItems } from '$lib/stores/pinnedStore';
import { places } from '$lib/stores/placesStore';
import { tasks, toggleTask, type Task } from '$lib/stores/plannerStore';
import { savedCommands } from '$lib/stores/savedCommandStore';
import { isSettingsOpen, settings, settingsSection } from '$lib/stores/settingsStore';
import { sqlConnections, sqlToOpen } from '$lib/stores/sqlStore';
import { newStickyNoteWanted, stickyNotes } from '$lib/stores/stickyNoteStore';
import { runningEntry, startTimer, stopTimer } from '$lib/stores/timeTrackerStore';
import { activeProjectId } from '$lib/stores/projectStore';
import {
  SHELLS, activeTabId, createTerminal, runSavedCommand, savedCommandName, setActiveTerminal, splitTerminal, terminals,
} from '$lib/stores/terminalStore';
import { theme, themeOptions } from '$lib/stores/theme';
import { openNote, vaultNotes } from '$lib/stores/vaultStore';
import { addStickyNote, showStickyNote, stickyTitle } from '$lib/stores/vaultStickyLinks';
import { addPlannerTask, ensureTasksLoaded, openTask } from '$lib/stores/vaultTaskLinks';
import { devUtilsTool } from '$lib/stores/viewStore';
import { addDays, dayString, nearDay } from '$lib/utils/days';
import { noteName } from '$lib/utils/vaultLinks';
import { SETTINGS_SECTIONS } from '../../components/layout/SettingsSidebar.svelte';
import { openWithDoubleClickAction } from '../../components/filesystem/hooks/useFileActions';
import { containerCommands, dockerCommands } from './containers';
import { goTo } from './goTo';
import { lookedUp, short } from './lists';
import { freePortCommand } from './ports';
import { fileStep, openProjectStep, openedProjects, projectCommand, showFolder, switchProjectStep } from './projects';

// ── Lists to pick from ───────────────────────────────────────────────────────

const folderCommands = derived([places, pinnedItems], ([$places, $pinned]): Command[] => [
  ...$places.map((place) => ({
    id: `place:${place.id}`,
    title: place.name,
    group: 'File Manager',
    keywords: place.id === 'recycle-bin' ? 'trash deleted files restore' : 'open folder files',
    run: () => showFolder(place.path),
  })),
  ...$pinned.map((item) => ({
    id: `pinned:${item.path.toLowerCase()}`,
    title: item.name,
    group: 'Pinned',
    detail: item.path,
    keywords: `open favorite ${item.is_dir ? 'folder' : 'file'} ${item.path}`,
    run: () => (item.is_dir ? showFolder(item.path) : openWithDoubleClickAction(item)),
  })),
]);

const savedCommandCommands = derived(savedCommands, ($saved) =>
  $saved.map((command): Command => ({
    id: `saved:${command.id}`,
    title: `${command.run ? 'Run' : 'Type'}: ${savedCommandName(command)}`,
    group: 'Saved commands',
    detail: command.folder,
    keywords: `terminal saved ${command.command}`,
    run: () => {
      goTo('terminal');
      runSavedCommand(command);
    },
  })),
);

const connectionCommands = derived(sqlConnections, ($connections) =>
  $connections.map((connection): Command => ({
    id: `sql-connection:${connection.id}`,
    title: `Connect to ${connection.name}`,
    group: 'SQL',
    detail: `${connection.host}:${connection.port}/${connection.database}`,
    keywords: `postgres database open ${connection.host} ${connection.database}`,
    run: () => {
      sqlToOpen.set(connection);
      goTo('sql');
    },
  })),
);

/** There can be a lot of these, so they only come up in a search. */
export const searchedCommands: Readable<Command[]> = derived(
  [openedProjects, containerCommands, savedCommandCommands, connectionCommands, vaultNotes],
  ([$projects, $containers, $saved, $connections, $notes]) => [
    ...$projects.map((path) => projectCommand(path)),
    ...$containers,
    ...$saved,
    ...$connections,
    // The vault is only read once it's been opened, so nothing is created in Documents by searching here.
    ...$notes
      .filter((note) => note.content !== null)
      .map((note): Command => ({
        id: `note:${note.path}`,
        title: noteName(note.path),
        group: 'Vault notes',
        keywords: note.path,
        run: async () => {
          goTo('vault');
          await openNote(note.path);
        },
      })),
  ],
);

const orWhenNone = (list: Readable<Command[]>, none: string) => derived(list, ($list) => ($list.length ? $list : none));

// ── Sticky notes and tasks ───────────────────────────────────────────────────

const newStickyStep = (): Step => ({
  title: 'New sticky note',
  placeholder: 'What should it say?',
  typed: (text) => [
    {
      id: 'sticky-add',
      title: `Add “${short(text)}”`,
      group: 'Sticky Notes',
      run: async () => {
        const note = await addStickyNote(text);
        showNotice({ text: 'Added a sticky note.', action: { label: 'Show', run: () => showStickyNote(note.id) } });
      },
    },
  ],
  list: readable<Command[]>([
    {
      id: 'sticky-window',
      title: 'Write it on a note, with a color and size…',
      group: 'Or',
      run: () => {
        goTo('notes');
        newStickyNoteWanted.set(true);
      },
    },
  ]),
});

// ── Time Tracker ─────────────────────────────────────────────────────────────

const startTimerStep = (): Step => ({
  title: 'Start a timer',
  placeholder: 'What are you working on?',
  typed: (text) => [
    {
      id: 'time-start',
      title: `Time “${short(text)}”`,
      group: 'Time Tracker',
      run: async () => {
        await startTimer(text, { projectId: get(activeProjectId), projectName: null });
        showNotice({ text: 'Timing', about: short(text) });
      },
    },
  ],
});

const stopTimerCommand: Command = {
  id: 'time:stop',
  title: 'Stop the timer',
  group: 'Time Tracker',
  keywords: 'time tracker clock pause end',
  run: async () => {
    const entry = get(runningEntry);
    if (!entry) {
      showNotice({ text: 'No timer is running.' });
      return;
    }
    await stopTimer();
    showNotice({ text: 'Stopped timing', about: entry.description || 'your timer' });
  },
};

const findStickyStep = (): Step => ({
  title: 'Find a sticky note',
  placeholder: 'Type part of what it says',
  list: derived(stickyNotes, ($notes) =>
    $notes.length
      ? [...$notes]
          .sort((a, b) => b.z - a.z)
          .map((note): Command => ({
            id: `sticky:${note.id}`,
            title: stickyTitle(note.text) || 'Empty note',
            group: 'Sticky Notes',
            detail: note.popped_out ? 'Floating' : undefined,
            keywords: note.text,
            run: () => {
              isSettingsOpen.set(false);
              return showStickyNote(note.id);
            },
          }))
      : 'There are no sticky notes yet.',
  ),
});

function newTaskStep(): Step {
  const today = dayString();
  const days: [string, string | null][] = [
    ['for today', today],
    ['for tomorrow', addDays(today, 1)],
    ['without a date', null],
  ];
  return {
    title: 'New task',
    placeholder: 'What needs doing?',
    list: readable('Type the task, then pick when it’s for.'),
    typed: (text) =>
      days.map(([when, day]) => ({
        id: `task-add:${when}`,
        title: `Add “${short(text)}” ${when}`,
        group: 'Planner',
        run: async () => {
          // The new one goes after those there are.
          await ensureTasksLoaded();
          const task = await addPlannerTask(text, day);
          showNotice({ text: 'Added a task:', about: short(text), action: { label: 'Show', run: () => openTask(task.id) } });
        },
      })),
  };
}

function taskStep(title: string, pick: (task: Task) => unknown): Step {
  return {
    title,
    placeholder: 'Which task?',
    list: lookedUp(async () => {
      await ensureTasksLoaded();
      const open = get(tasks).filter((task) => !task.completed);
      // Those that are due first, and those without a date last.
      open.sort((a, b) => (a.due_date ?? '9').localeCompare(b.due_date ?? '9') || a.sort_order - b.sort_order);
      if (!open.length) return 'Nothing is left to do in the Planner.';
      return open.map((task) => ({
        id: `task:${task.id}`,
        title: task.title,
        group: 'Planner',
        detail: task.due_date ? nearDay(task.due_date) : undefined,
        run: () => pick(task),
      }));
    }),
  };
}

async function completeTask(task: Task) {
  await toggleTask(task.id);
  showNotice({ text: 'Done:', about: short(task.title), action: { label: 'Undo', run: () => toggleTask(task.id) } });
}

// ── Gantt projects and API requests ──────────────────────────────────────────

const ganttStep = (): Step => ({
  title: 'Open Gantt project',
  placeholder: 'Which project?',
  list: lookedUp(async () => {
    const projects = await loadProjects();
    if (!projects.length) return 'There are no Gantt projects yet.';
    return projects.map((project) => ({
      id: `gantt:${project.id}`,
      title: project.name,
      group: 'Gantt Chart',
      keywords: project.description ?? '',
      run: async () => {
        goTo('gantt');
        await loadProjectData(project.id);
      },
    }));
  }),
});

function requestCommand(request: ApiRequest, group: string): Command {
  return {
    id: `request:${group}:${request.id}`,
    title: request.name || request.url || 'Unnamed request',
    group,
    detail: request.method,
    keywords: `${request.method} ${request.url}`,
    run: () => {
      apiStore.setActiveRequest(request);
      goTo('api');
    },
  };
}

const requestStep = (): Step => ({
  title: 'Open API request',
  placeholder: 'Type part of its name or address',
  list: derived(apiStore, ({ collections, history }) => {
    const requests = [
      ...collections.flatMap((collection) => collection.requests.map((request) => requestCommand(request, collection.name))),
      ...history.map((request) => requestCommand(request, 'History')),
    ];
    return requests.length ? requests : 'No requests have been saved or sent yet.';
  }),
});

const environmentStep = (): Step => ({
  title: 'Switch API environment',
  placeholder: 'Which environment?',
  list: derived(environments, ({ environments: all, active }) =>
    all.map(({ id, name }): Command => ({
      id: `environment:${id}`,
      title: name || 'Unnamed',
      group: 'API Tester',
      shortcut: id === active ? 'In use' : undefined,
      run: () => {
        environments.use(id);
        showNotice({ text: 'API requests now use', about: name || 'Unnamed' });
      },
    })),
  ),
});

const terminalStep = (): Step => ({
  title: 'Go to a terminal',
  placeholder: 'Which tab?',
  list: derived([terminals, activeTabId], ([$tabs, $active]) =>
    $tabs.length
      ? $tabs.map((tab): Command => ({
          id: `terminal-tab:${tab.id}`,
          title: tab.title,
          group: 'Terminal',
          shortcut: tab.id === $active ? 'In use' : undefined,
          run: () => {
            goTo('terminal');
            setActiveTerminal(tab.id);
          },
        }))
      : 'No terminals are open.',
  ),
});

// ── All of them ──────────────────────────────────────────────────────────────

const step = (id: string, title: string, group: string, keywords: string, next: () => Step): Command => ({
  id,
  title: `${title}…`,
  group,
  keywords,
  next,
});

const terminalCommand = (id: string, title: string, keywords: string, act: () => void): Command => ({
  id: `terminal:${id}`,
  title,
  group: 'Terminal',
  keywords: `shell console ${keywords}`,
  run: () => {
    goTo('terminal');
    act();
  },
});

const fixedCommands: Command[] = [
  terminalCommand('new', 'New terminal tab', '', () => createTerminal()),
  ...SHELLS.filter((shell) => shell.id !== 'pwsh').map((shell) =>
    terminalCommand(`new-${shell.id}`, `New ${shell.label} tab`, `terminal ${shell.id} bash linux`, () => createTerminal(shell.id)),
  ),
  terminalCommand('split-right', 'Split terminal to the right', 'pane side by side screen', () => splitTerminal('row')),
  terminalCommand('split-below', 'Split terminal below', 'pane down screen', () => splitTerminal('column')),
  step('terminal:go-to', 'Go to a terminal', 'Terminal', 'switch tab', terminalStep),
  step('terminal:saved', 'Run a saved command', 'Terminal', 'type script', () => ({
    title: 'Run a saved command',
    placeholder: 'Which command?',
    list: orWhenNone(savedCommandCommands, 'No commands have been saved yet. Add them beside the terminal.'),
  })),
  {
    id: 'vault:today',
    title: "Today's note",
    group: 'Vault',
    keywords: 'daily journal day diary',
    run: async () => {
      goTo('vault');
      await openDay(dayString());
    },
  },
  step('time:start', 'Start a timer', 'Time Tracker', 'time tracker clock track begin focus', startTimerStep),
  stopTimerCommand,
  step('sticky:new', 'New sticky note', 'Sticky Notes', 'add write reminder', newStickyStep),
  step('sticky:find', 'Find a sticky note', 'Sticky Notes', 'search open go to', findStickyStep),
  step('task:new', 'New task', 'Planner', 'add todo to do reminder', newTaskStep),
  step('task:done', 'Complete a task', 'Planner', 'tick check off finish done todo', () => taskStep('Complete a task', completeTask)),
  step('task:open', 'Open a task', 'Planner', 'find edit todo', () =>
    taskStep('Open a task', (task) => {
      isSettingsOpen.set(false);
      return openTask(task.id);
    }),
  ),
  ...dockerCommands,
  step('sql:connect', 'Connect to a database', 'SQL', 'postgres open connection', () => ({
    title: 'Connect to a database',
    placeholder: 'Which connection?',
    list: orWhenNone(connectionCommands, 'No connections have been saved yet.'),
  })),
  step('gantt:open', 'Open Gantt project', 'Gantt Chart', 'timeline chart', ganttStep),
  {
    id: 'api:new',
    title: 'New API request',
    group: 'API Tester',
    keywords: 'http rest call',
    run: () => {
      apiStore.createNewRequest();
      goTo('api');
    },
  },
  step('api:open', 'Open API request', 'API Tester', 'http saved collection history', requestStep),
  freePortCommand,
  step('api:environment', 'Switch API environment', 'API Tester', 'variables', environmentStep),
];

const openCommands: Command[] = [
  step('project:switch', 'Switch project', 'Projects', 'project go into leave new make defaults', switchProjectStep),
  step('open:project', 'Open project', 'Open', 'repository folder git code switch', openProjectStep),
  step('open:file', 'Open file', 'Open', 'find go to recent', () => fileStep()),
];

/** The commands that are listed before anything is typed. */
export const baseCommands: Readable<Command[]> = derived(
  [settings, folderCommands, theme, themeOptions],
  ([$settings, $folders, $theme, $themeOptions]) => [
    ...openCommands,
    ...$settings.navItems.map((item) => ({
      id: `tool:${item.id}`,
      title: item.label,
      group: 'Go to',
      keywords: 'tool open',
      run: () => goTo(item.id),
    })),
    ...fixedCommands,
    ...$folders,
    ...DEV_UTILITIES.map((tool) => ({
      id: `utility:${tool.id}`,
      title: tool.name,
      group: 'Dev Utilities',
      keywords: tool.hint,
      run: () => {
        devUtilsTool.set(tool.id);
        goTo('utils');
      },
    })),
    ...SETTINGS_SECTIONS.map((section) => ({
      id: `settings:${section.id}`,
      title: `${section.label} settings`,
      group: 'Settings',
      keywords: 'preferences options',
      run: () => {
        settingsSection.set(section.id);
        isSettingsOpen.set(true);
      },
    })),
    ...$themeOptions.map((option) => ({
      id: `theme:${option.value}`,
      title: `${option.label} theme`,
      group: 'Themes',
      keywords: 'color appearance',
      shortcut: $theme === option.value ? 'In use' : undefined,
      run: () => theme.set(String(option.value)),
    })),
  ],
);
