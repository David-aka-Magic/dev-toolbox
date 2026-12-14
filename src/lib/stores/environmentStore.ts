import { derived, get, writable } from 'svelte/store';
import { savedList } from '$lib/data/savedList';
import type { VariableValues } from '$lib/utils/apiVariables';

/** Somewhere an API runs, like on this computer or on a test server. */
export interface Environment {
  id: string;
  name: string;
}

/** Written as {{name}} in a request. */
export interface Variable {
  id: string;
  name: string;
  /** Its value in each environment, by the environment's ID. */
  values: Record<string, string>;
}

interface EnvironmentState {
  environments: Environment[];
  variables: Variable[];
  /** The ID of the environment that requests are sent to. */
  active: string;
}

/** Where they were all kept, together, before they moved to the database. */
const LEGACY_KEY = 'api-environments';
/** Which one is in use is up to each computer, so it stays here. */
const ACTIVE_KEY = 'api-environment-active';

function usual(): EnvironmentState {
  return {
    environments: [{ id: 'local', name: 'Local' }, { id: 'staging', name: 'Staging' }],
    variables: [{ id: 'baseUrl', name: 'baseUrl', values: {} }, { id: 'token', name: 'token', values: {} }],
    active: 'local',
  };
}

function legacyState(): Partial<EnvironmentState> | null {
  try {
    return JSON.parse(localStorage.getItem(LEGACY_KEY) ?? 'null');
  } catch {
    return null;
  }
}

const isEnvironment = (e: unknown): e is Environment =>
  typeof (e as Environment)?.id === 'string' && typeof (e as Environment).name === 'string';
const isVariable = (v: unknown): v is Variable =>
  typeof (v as Variable)?.id === 'string' && typeof (v as Variable).name === 'string' && typeof (v as Variable).values === 'object';

function createStore() {
  const environmentList = savedList<Environment>('api-environment', {
    legacy: { key: LEGACY_KEY, read: (s) => ((s as EnvironmentState)?.environments ?? []).filter(isEnvironment) },
    initial: usual().environments,
  });
  const variableList = savedList<Variable>('api-variable', {
    legacy: { key: LEGACY_KEY, read: (s) => ((s as EnvironmentState)?.variables ?? []).filter(isVariable) },
    initial: usual().variables,
  });
  const active = writable<string>(localStorage.getItem(ACTIVE_KEY) ?? legacyState()?.active ?? usual().active);
  active.subscribe((id) => localStorage.setItem(ACTIVE_KEY, id));

  // The first time, there are none: start with the usual ones. There's always one
  // environment after that, so none means it's the first time.
  Promise.all([environmentList.ready, variableList.ready]).then(() => {
    if (get(environmentList).length) return;
    environmentList.set(usual().environments);
    if (!get(variableList).length) variableList.set(usual().variables);
  });

  const state = derived([environmentList, variableList, active], ([$environments, $variables, $active]) => ({
    environments: $environments.length ? $environments : usual().environments,
    variables: $variables,
    active: $active,
  }));

  const changeVariable = (id: string, how: (variable: Variable) => Variable) =>
    variableList.update((list) => list.map((v) => (v.id === id ? how(v) : v)));

  return {
    subscribe: state.subscribe,
    use: (id: string) => active.set(id),
    addEnvironment: (name: string) => environmentList.update((list) => [...list, { id: crypto.randomUUID(), name }]),
    renameEnvironment: (id: string, name: string) =>
      environmentList.update((list) => list.map((e) => (e.id === id ? { ...e, name } : e))),
    /** There's always one left. */
    removeEnvironment(id: string) {
      const left = get(environmentList).filter((e) => e.id !== id);
      if (!left.length) return;
      environmentList.set(left);
      variableList.update((list) =>
        list.map((v) => {
          if (!(id in v.values)) return v;
          const { [id]: _, ...values } = v.values;
          return { ...v, values };
        }),
      );
      if (get(active) === id) active.set(left[0].id);
    },
    addVariable: () => variableList.update((list) => [...list, { id: crypto.randomUUID(), name: '', values: {} }]),
    renameVariable: (id: string, name: string) => changeVariable(id, (v) => ({ ...v, name })),
    setValue: (id: string, environment: string, value: string) =>
      changeVariable(id, (v) => ({ ...v, values: { ...v.values, [environment]: value } })),
    removeVariable: (id: string) => variableList.update((list) => list.filter((v) => v.id !== id)),
  };
}

export const environments = createStore();

export const activeEnvironment = derived(
  environments,
  ($e) => $e.environments.find((e) => e.id === $e.active) ?? $e.environments[0],
);

/** The values in the environment in use. Pasted ones often come with a space or line break. */
export const variableValues = derived([environments, activeEnvironment], ([$e, $active]) => {
  const values: VariableValues = {};
  for (const { name, values: all } of $e.variables) if (name.trim()) values[name.trim()] = (all[$active.id] ?? '').trim();
  return values;
});
