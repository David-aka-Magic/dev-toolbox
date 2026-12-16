<script lang="ts">
  // The history of one synced row, as the team server has it: who changed what and when,
  // what lost a conflict, and "Put back" to make it as it was after an older change.
  // Putting back is an edit made here, so it syncs and follows the conflict rules like any
  // other (team_history.rs). History starts when the row reached the space it's in now.
  import Modal from '../ui/Modal.svelte';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { itemHistory, putBack, sharedProjects, type HistoryEntry, type ItemHistory } from '$lib/stores/teamServerStore';

  let {
    kind,
    id,
    name,
    labels,
    onclose,
    onputback = () => {},
  }: {
    /** What the server calls the kind of row, like `gantt_tasks`. */
    kind: string;
    id: string;
    /** What it's called, for the title. */
    name: string;
    /**
     * The fields to show, by name, with what to call them. A field holding JSON is shown
     * by its keys, as `data.command`. Fields not named here, like a sort order, aren't shown.
     */
    labels: Record<string, string>;
    onclose: () => void;
    onputback?: () => void;
  } = $props();

  let history = $state<ItemHistory | null>(null);
  let error = $state('');
  let busy = $state(false);
  let opened = $state<number | null>(null);

  $effect(() => {
    const [k, i] = [kind, id];
    history = null;
    error = '';
    itemHistory(k, i)
      .then((h) => (history = h))
      .catch((e) => (error = String(e)));
  });

  const viewer = $derived(!!history?.space && $sharedProjects.find((p) => p.id === history?.space)?.role === 'viewer');

  /** A row's fields, with JSON fields spread out by key. */
  function flat(fields: Record<string, unknown> | undefined): Record<string, unknown> {
    const out: Record<string, unknown> = {};
    for (const [field, value] of Object.entries(fields ?? {})) {
      if (value && typeof value === 'object' && !Array.isArray(value)) {
        for (const [key, inner] of Object.entries(value)) out[`${field}.${key}`] = inner;
      } else {
        out[field] = value;
      }
    }
    return out;
  }

  const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);
  const shown = $derived(Object.keys(labels));

  /** The shown fields that differ between two versions. */
  function differences(now: Record<string, unknown> | undefined, before: Record<string, unknown> | undefined): string[] {
    const [a, b] = [flat(now), flat(before)];
    return shown.filter((key) => !same(a[key], b[key]));
  }

  function show(value: unknown): string {
    if (value === null || value === undefined || value === '') return '(empty)';
    if (typeof value === 'boolean') return value ? 'Yes' : 'No';
    const text = typeof value === 'string' ? value : JSON.stringify(value);
    return text.length > 120 ? `${text.slice(0, 120)}…` : text;
  }

  function list(keys: string[]): string {
    const names = keys.map((k) => labels[k]);
    return names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  }

  function summary(entry: HistoryEntry, older: HistoryEntry | undefined, oldest: boolean): string {
    if (!entry.applied) return 'Lost a conflict, so nothing changed';
    if (entry.deleted) return 'Deleted';
    if (!older) return oldest ? 'First version' : 'Changed';
    if (older.row_deleted) return 'Brought back';
    const changed = differences(entry.fields, older.fields);
    return changed.length ? `Changed ${list(changed)}` : 'Changed details that aren\'t shown here';
  }

  /** What lost a conflict on one side, as shown fields: a JSON field is shown by its keys. */
  function overruled(entry: HistoryEntry, side: 'incoming' | 'existing'): { key: string; value: unknown }[] {
    const rows: { key: string; value: unknown }[] = [];
    for (const o of entry.overruled) {
      if (o.side !== side || !o.field) continue;
      for (const [key, value] of Object.entries(flat({ [o.field]: o.value }))) {
        if (labels[key]) rows.push({ key, value });
      }
    }
    return rows;
  }

  function when(iso: string): string {
    return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  }

  /** Whether putting this version back would change anything that's shown. */
  function canPutBack(index: number): boolean {
    if (!history || viewer || index === 0) return false;
    const entry = history.entries[index];
    const now = history.entries[0];
    return entry.applied && !entry.row_deleted && (now.row_deleted || differences(entry.fields, now.fields).length > 0);
  }

  async function restore(entry: HistoryEntry) {
    if (!history) return;
    const now = history.entries[0];
    const changed = differences(entry.fields, now.fields);
    const message = now.row_deleted
      ? `Bring "${name}" back as it was on ${when(entry.made_at)}?`
      : `Put ${list(changed)} back as ${changed.length === 1 ? 'it was' : 'they were'} on ${when(entry.made_at)}? It syncs like any other change, and stays in the history.`;
    if (!(await confirmAction(message, { title: 'Put back', confirm: 'Put back' }))) return;
    busy = true;
    try {
      await putBack(kind, id, entry.fields);
      onputback();
      onclose();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal open title="History of {name}" width="560px" on:close={onclose}>
  <div class="history">
    {#if error}
      <p class="error" role="alert">{error}</p>
    {:else if !history}
      <p class="quiet">Asking the team server…</p>
    {:else if history.entries.length === 0}
      <p class="quiet">The team server has no history for this yet. It starts with the first sync after it was made, or after its project was shared.</p>
    {:else}
      <ol>
        {#each history.entries as entry, index (entry.seq)}
          {@const older = history.entries[index + 1]}
          {@const changed = older ? differences(entry.fields, older.fields) : []}
          {@const lost = overruled(entry, 'incoming')}
          {@const replaced = overruled(entry, 'existing')}
          <li class:lost={!entry.applied}>
            <div class="head">
              <button class="toggle" aria-expanded={opened === entry.seq} onclick={() => (opened = opened === entry.seq ? null : entry.seq)}>
                <span class="what">{summary(entry, older, index === history.entries.length - 1 && !history.more)}</span>
                <span class="who">{entry.made_by ?? 'someone whose account is gone'} · {when(entry.made_at)}{index === 0 ? ' · now' : ''}</span>
              </button>
              {#if canPutBack(index)}
                <button class="put-back" disabled={busy} onclick={() => restore(entry)}>Put back</button>
              {/if}
            </div>
            {#if opened === entry.seq}
              <dl>
                {#each changed as key (key)}
                  <dt>{labels[key]}</dt>
                  <dd><span class="old">{show(flat(older?.fields)[key])}</span> → {show(flat(entry.fields)[key])}</dd>
                {/each}
                {#if !older}
                  {#each shown.filter((k) => flat(entry.fields)[k] !== undefined) as key (key)}
                    <dt>{labels[key]}</dt>
                    <dd>{show(flat(entry.fields)[key])}</dd>
                  {/each}
                {/if}
                {#each lost as o, i (i)}
                  <dt>{labels[o.key]}</dt>
                  <dd class="old">Wanted {show(o.value)}, but a change by a higher role, or a later one, won</dd>
                {/each}
                {#each replaced as o, i (i)}
                  <dt>{labels[o.key]}</dt>
                  <dd class="old">Replaced {show(o.value)}, from a change made at the same time</dd>
                {/each}
              </dl>
            {/if}
          </li>
        {/each}
      </ol>
      {#if history.more}
        <p class="quiet">Older changes aren't shown.</p>
      {/if}
      {#if viewer}
        <p class="quiet">You're a viewer in this project, so you can look at its history but not put things back.</p>
      {/if}
    {/if}
  </div>
</Modal>

<style>
  .history {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 60vh;
    overflow-y: auto;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  li {
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 6px 8px;
  }
  li.lost {
    opacity: 0.75;
    border-style: dashed;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .toggle {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    background: none;
    border: none;
    padding: 0;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .what {
    color: var(--text-main);
    font-size: 13px;
  }
  .who,
  .quiet {
    color: var(--text-muted);
    font-size: 12px;
  }
  .quiet {
    margin: 0;
  }
  .put-back {
    background: var(--hover-bg);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font: inherit;
    font-size: 12px;
    cursor: pointer;
    flex-shrink: 0;
  }
  .put-back:hover:not(:disabled) {
    border-color: var(--border-focus);
  }
  .put-back:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 3px 10px;
    margin: 8px 0 2px;
    font-size: 12px;
  }
  dt {
    color: var(--text-muted);
  }
  dd {
    margin: 0;
    color: var(--text-main);
    word-break: break-word;
    white-space: pre-wrap;
  }
  .old {
    color: var(--text-muted);
  }
  .error {
    margin: 0;
    color: #f87171;
    font-size: 12px;
  }
</style>
