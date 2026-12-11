import { derived, writable } from 'svelte/store';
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

const STORAGE_KEY = 'api-environments';

function usual(): EnvironmentState {
  return {
    environments: [{ id: 'local', name: 'Local' }, { id: 'staging', name: 'Staging' }],
    variables: [{ id: 'baseUrl', name: 'baseUrl', values: {} }, { id: 'token', name: 'token', values: {} }],
    active: 'local',
  };
}

function load(): EnvironmentState {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
    if (!Array.isArray(saved?.environments) || !saved.environments.length || !Array.isArray(saved.variables)) return usual();
    return saved;
  } catch {
    return usual();
  }
}

function createStore() {
  const { subscribe, update } = writable<EnvironmentState>(load());

  function change(how: (state: EnvironmentState) => EnvironmentState) {
    update((state) => {
      const next = how(state);
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
      return next;
    });
  }

  const changeVariable = (id: string, how: (variable: Variable) => Variable) =>
    change((s) => ({ ...s, variables: s.variables.map((v) => (v.id === id ? how(v) : v)) }));

  return {
    subscribe,
    use: (id: string) => change((s) => ({ ...s, active: id })),
    addEnvironment: (name: string) =>
      change((s) => ({ ...s, environments: [...s.environments, { id: crypto.randomUUID(), name }] })),
    renameEnvironment: (id: string, name: string) =>
      change((s) => ({ ...s, environments: s.environments.map((e) => (e.id === id ? { ...e, name } : e)) })),
    /** There's always one left. */
    removeEnvironment: (id: string) =>
      change((s) => {
        const environments = s.environments.filter((e) => e.id !== id);
        if (!environments.length) return s;
        const variables = s.variables.map((v) => {
          const { [id]: _, ...values } = v.values;
          return { ...v, values };
        });
        return { environments, variables, active: s.active === id ? environments[0].id : s.active };
      }),
    addVariable: () =>
      change((s) => ({ ...s, variables: [...s.variables, { id: crypto.randomUUID(), name: '', values: {} }] })),
    renameVariable: (id: string, name: string) => changeVariable(id, (v) => ({ ...v, name })),
    setValue: (id: string, environment: string, value: string) =>
      changeVariable(id, (v) => ({ ...v, values: { ...v.values, [environment]: value } })),
    removeVariable: (id: string) => change((s) => ({ ...s, variables: s.variables.filter((v) => v.id !== id) })),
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
