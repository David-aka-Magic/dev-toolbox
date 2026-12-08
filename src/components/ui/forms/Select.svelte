<script lang="ts">
  export let value: string | number;
  export let label: string = '';

  // Options can be passed as an array of objects
  export let options: { value: string | number; label: string }[] = [];

  const id = `select-${Math.random().toString(36).slice(2, 10)}`;
</script>

<div class="form-group">
  {#if label}
    <label for={id}>{label}</label>
  {/if}

  <select {id} bind:value on:change>
    {#each options as option}
      <option value={option.value}>{option.label}</option>
    {/each}
  </select>
</div>

<style>
  .form-group { display: flex; flex-direction: column; gap: 8px; width: 100%; }
  label { font-size: 0.85rem; font-weight: 500; color: var(--text-main); }
  
  select {
    background: var(--bg-main);
    border: 1px solid var(--border);
    color: var(--text-main);
    padding: 10px;
    border-radius: 4px;
    outline: none;
    cursor: pointer;
  }
  select:focus { border-color: var(--border-focus); }
</style>