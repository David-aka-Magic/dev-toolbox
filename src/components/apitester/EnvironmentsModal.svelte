<script lang="ts">
  // The variables and what each one is in every environment, side by side.
  import { tick } from 'svelte';
  import { environments, type Environment, type Variable } from '$lib/stores/environmentStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import Modal from '../ui/Modal.svelte';

  let { onclose }: { onclose: () => void } = $props();

  /** For the first environment, and for the others. */
  const EXAMPLES: Record<string, string[]> = {
    baseUrl: ['http://localhost:3000', 'https://staging.example.com'],
    token: ['abc123', 'abc123'],
  };

  let table = $state<HTMLElement>();

  const repeated = (variable: Variable) =>
    !!variable.name.trim() && $environments.variables.some((v) => v.id !== variable.id && v.name.trim() === variable.name.trim());

  async function addVariable() {
    environments.addVariable();
    await tick();
    table?.querySelector<HTMLInputElement>('tbody tr:last-child input')?.focus();
  }

  async function addEnvironment() {
    environments.addEnvironment('New');
    await tick();
    const name = [...(table?.querySelectorAll<HTMLInputElement>('thead input') ?? [])].pop();
    name?.focus();
    name?.select();
  }

  async function removeEnvironment({ id, name }: Environment) {
    const used = $environments.variables.some((v) => v.values[id]);
    if (used && !(await confirmAction(`Delete ${name} and its values?`, { title: 'Delete environment', confirm: 'Delete', danger: true }))) return;
    environments.removeEnvironment(id);
  }

  async function removeVariable({ id, name, values }: Variable) {
    const used = Object.values(values).some(Boolean);
    if (used && !(await confirmAction(`Delete ${name || 'this variable'} and its values?`, { title: 'Delete variable', confirm: 'Delete', danger: true }))) return;
    environments.removeVariable(id);
  }

  const text = (e: Event) => (e.currentTarget as HTMLInputElement).value;
</script>

<Modal open title="Environments" width="760px" on:close={onclose}>
  <p class="hint">
    Write a variable as <code>{'{{baseUrl}}'}</code> in the address, parameters, headers or body of a request. It becomes the
    value for the environment you've picked.
  </p>
  <div class="scroll">
    <table bind:this={table}>
      <thead>
        <tr>
          <th scope="col" class="variable">Variable</th>
          {#each $environments.environments as environment (environment.id)}
            <th scope="col">
              <div class="cell">
                <input
                  class="name"
                  value={environment.name}
                  aria-label="Name of the environment"
                  oninput={(e) => environments.renameEnvironment(environment.id, text(e))}
                />
                {#if $environments.environments.length > 1}
                  <button class="remove" title="Delete {environment.name}" aria-label="Delete {environment.name}" onclick={() => removeEnvironment(environment)}>✕</button>
                {/if}
              </div>
            </th>
          {/each}
          <th class="end"><button class="add" onclick={addEnvironment} title="Add an environment, such as Production">+ Environment</button></th>
        </tr>
      </thead>
      <tbody>
        {#each $environments.variables as variable (variable.id)}
          <tr>
            <td>
              <input
                class="code"
                class:wrong={repeated(variable)}
                value={variable.name}
                placeholder="name"
                aria-label="Name of the variable"
                title={repeated(variable) ? 'There is another variable with this name' : undefined}
                spellcheck="false"
                oninput={(e) => environments.renameVariable(variable.id, text(e).replace(/[{}]/g, ''))}
              />
            </td>
            {#each $environments.environments as environment, i (environment.id)}
              <td>
                <input
                  class="code"
                  value={variable.values[environment.id] ?? ''}
                  placeholder={EXAMPLES[variable.name]?.[i ? 1 : 0] ?? ''}
                  aria-label="{variable.name || 'Value'} in {environment.name}"
                  spellcheck="false"
                  autocomplete="off"
                  oninput={(e) => environments.setValue(variable.id, environment.id, text(e))}
                />
              </td>
            {/each}
            <td class="end">
              <button class="remove" title="Delete {variable.name || 'this variable'}" aria-label="Delete {variable.name || 'this variable'}" onclick={() => removeVariable(variable)}>✕</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <button class="add" onclick={addVariable}>+ Variable</button>
  <div slot="footer"><button class="done" onclick={onclose}>Done</button></div>
</Modal>

<style>
  .hint { margin: 0 0 14px; font-size: 12px; line-height: 1.5; }
  code, .code { font-family: 'Cascadia Mono', Consolas, monospace; font-size: 12px; }
  code { color: var(--text-main); }

  .scroll { max-height: calc(95vh - 270px); margin-bottom: 10px; overflow: auto; }
  table { width: 100%; border-collapse: collapse; }
  th, td { min-width: 150px; padding: 3px; text-align: left; }
  thead th { position: sticky; top: 0; z-index: 1; background: var(--bg-header); font-size: 12px; font-weight: 600; }
  .variable { padding-left: 10px; }
  .end { width: 1px; min-width: 0; white-space: nowrap; }
  .cell { display: flex; align-items: center; }

  input {
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    padding: 7px 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
    outline: none;
    background: var(--bg-input);
    color: var(--text-main);
  }
  input.name { border-color: transparent; background: transparent; font: inherit; }
  input.name:hover { border-color: var(--border); }
  input:focus, input.name:focus { border-color: var(--border-focus); }
  input.wrong { border-color: #ef4444; }
  input::placeholder { color: var(--text-muted); opacity: 0.5; }

  .remove { flex: none; width: 26px; height: 26px; padding: 0; border: none; border-radius: 4px; background: transparent; color: var(--text-muted); cursor: pointer; }
  .remove:hover { background: var(--hover-bg); color: #ef4444; }
  .add { padding: 5px 10px; border: 1px dashed var(--border); border-radius: 4px; background: transparent; color: var(--text-muted); font-size: 12px; cursor: pointer; }
  .add:hover { border-color: var(--border-focus); color: var(--text-main); }
  .done { padding: 7px 16px; border: 1px solid var(--border-focus); border-radius: 4px; background: var(--border-focus); color: var(--accent-text); font-size: 13px; cursor: pointer; }
  .done:hover { filter: brightness(1.1); }
</style>
