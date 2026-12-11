<script lang="ts">
  import { registerToolCommands } from '$lib/stores/commandStore';
  import { activeTabId, closePane, paneFolders, paneLabel, resizeSplit, splitTerminal, tabs, type TerminalPane } from '$lib/stores/terminalStore';
  import { startTerminalDrag, terminalDrag } from '$lib/stores/terminalDragStore';
  import { pinName } from '$lib/stores/pinnedStore';
  import { placePanes, type PaneDivider, type PaneRect, type PaneSide, type SplitDirection } from '$lib/utils/paneLayout';
  import Terminal from './Terminal.svelte';

  /** The smallest a terminal can be dragged to. */
  const MIN_SIZE = { row: 140, column: 80 };

  let view: HTMLDivElement;
  let dragging = $state('');

  // The terminals of every tab, always in the order they were opened. Moving one to another
  // tab then leaves it where it is in the page, or it would lose its place in what it shows.
  const placed = $derived(
    $tabs
      .flatMap((tab) => {
        const { panes } = placePanes(tab.layout);
        return tab.panes.map((pane) => ({ pane, tab, rect: panes[pane.id] }));
      })
      .sort((a, b) => a.pane.order - b.pane.order),
  );
  const activeTab = $derived($tabs.find((tab) => tab.id === $activeTabId));
  const dividers = $derived(activeTab ? placePanes(activeTab.layout).dividers : []);

  $effect(() =>
    registerToolCommands('terminal', [
      { id: 'terminal:close', title: 'Close this terminal', group: 'Terminal', keywords: 'shell tab pane end', shortcut: 'Ctrl+Shift+W', run: () => { if (activeTab) closePane(activeTab.activePane); } },
    ]),
  );

  /** The half of a terminal that what's being dragged would get. */
  const preview = $derived.by(() => {
    const drop = $terminalDrag?.drop;
    if (!drop || drop === 'own-tab') return null;
    const rect = placed.find(({ pane }) => pane.id === drop.pane)?.rect;
    return rect ? placeOf(halfOf(rect, drop.side)) : null;
  });

  function halfOf(r: PaneRect, side: PaneSide): PaneRect {
    if (side === 'left' || side === 'right') {
      return { ...r, width: r.width / 2, x: side === 'left' ? r.x : r.x + r.width / 2 };
    }
    return { ...r, height: r.height / 2, y: side === 'up' ? r.y : r.y + r.height / 2 };
  }

  const percent = (part: number) => `${part * 100}%`;
  const placeOf = (r: PaneRect) =>
    `left: ${percent(r.x)}; top: ${percent(r.y)}; width: ${percent(r.width)}; height: ${percent(r.height)}`;

  function dividerPlace({ direction, share, space }: PaneDivider): string {
    return direction === 'row'
      ? `left: ${percent(space.x + space.width * share)}; top: ${percent(space.y)}; height: ${percent(space.height)}`
      : `top: ${percent(space.y + space.height * share)}; left: ${percent(space.x)}; width: ${percent(space.width)}`;
  }

  function paneName(pane: TerminalPane, folder: string | undefined): string {
    return folder ? `${paneLabel(pane)} · ${pinName(folder)}` : paneLabel(pane);
  }

  // The typing follows the focus, so that's all it takes to go to one.
  function focusPane(e: Event) {
    (e.currentTarget as HTMLElement).closest('.pane')?.querySelector<HTMLElement>('.xterm-helper-textarea')?.focus();
  }

  function splitFrom(e: Event, direction: SplitDirection) {
    focusPane(e);
    splitTerminal(direction);
  }

  /** Puts the line at a distance in pixels from the start of the space it splits. */
  function moveDivider(tabId: string, { id, direction, space }: PaneDivider, position: number) {
    const size = direction === 'row' ? space.width * view.clientWidth : space.height * view.clientHeight;
    const min = MIN_SIZE[direction];
    if (size < min * 2) return;
    resizeSplit(tabId, id, Math.min(size - min, Math.max(min, position)) / size);
  }

  function dragDivider(e: PointerEvent, tabId: string, divider: PaneDivider) {
    if (e.button !== 0) return;
    // The typing stays in the terminal it was in.
    e.preventDefault();
    const line = e.currentTarget as HTMLElement;
    const { direction, space } = divider;
    const box = view.getBoundingClientRect();
    const start = direction === 'row' ? box.left + space.x * box.width : box.top + space.y * box.height;
    const from = direction === 'row' ? e.clientX : e.clientY;
    const move = (event: PointerEvent) => {
      const at = direction === 'row' ? event.clientX : event.clientY;
      // Not for the tiny movements in a double-click.
      if (!dragging && Math.abs(at - from) < 3) return;
      dragging = divider.id;
      moveDivider(tabId, divider, at - start);
    };
    line.setPointerCapture(e.pointerId);
    line.addEventListener('pointermove', move);
    line.addEventListener(
      'lostpointercapture',
      () => {
        line.removeEventListener('pointermove', move);
        dragging = '';
      },
      { once: true },
    );
  }

  function dividerKey(e: KeyboardEvent, tabId: string, divider: PaneDivider) {
    const { direction, share, space } = divider;
    const [back, forward] = direction === 'row' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
    if (e.key !== back && e.key !== forward) return;
    e.preventDefault();
    const size = direction === 'row' ? space.width * view.clientWidth : space.height * view.clientHeight;
    moveDivider(tabId, divider, share * size + (e.key === forward ? 24 : -24));
  }
</script>

<div class="terminal-view-container" bind:this={view}>
  {#each placed as { pane, tab, rect } (pane.id)}
    {@const visible = tab.id === $activeTabId}
    {@const split = tab.panes.length > 1}
    {@const active = tab.activePane === pane.id}
    {@const name = paneName(pane, $paneFolders[pane.id])}
    <div class="pane" class:hidden={!visible} style={placeOf(rect)} role="group" aria-label={name} data-terminal-pane={pane.id}>
      {#if split}
        <div class="pane-header" class:active>
          <button
            class="pane-name"
            tabindex="-1"
            onmousedown={(e) => { e.preventDefault(); focusPane(e); }}
            onpointerdown={(e) => startTerminalDrag(e, 'pane', pane.id, name)}
            title={`${$paneFolders[pane.id] ?? name}\nDrag to move it, or up to the tabs to give it its own`}
          >{name}</button>
          <button class="pane-btn" onclick={(e) => splitFrom(e, 'row')} title="Split to the right (Alt+Shift++)" aria-label="Split to the right">
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true"><rect x="1.5" y="2.5" width="13" height="11" rx="1.5" /><line x1="8" y1="2.5" x2="8" y2="13.5" /></svg>
          </button>
          <button class="pane-btn" onclick={(e) => splitFrom(e, 'column')} title="Split below (Alt+Shift+-)" aria-label="Split below">
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true"><rect x="1.5" y="2.5" width="13" height="11" rx="1.5" /><line x1="1.5" y1="8" x2="14.5" y2="8" /></svg>
          </button>
          <button class="pane-btn close" onclick={() => closePane(pane.id)} title="Close this terminal (Ctrl+Shift+W)" aria-label="Close {name}">✕</button>
        </div>
      {/if}
      <div class="pane-body">
        <Terminal terminalId={pane.id} profile={pane.profile} folder={pane.folder} {visible} focused={active} {split} />
      </div>
    </div>
  {/each}

  {#if activeTab}
    {#each dividers as divider (divider.id)}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="divider {divider.direction}"
        class:dragging={dragging === divider.id}
        style={dividerPlace(divider)}
        role="separator"
        aria-orientation={divider.direction === 'row' ? 'vertical' : 'horizontal'}
        aria-label="Resize the terminals"
        tabindex="0"
        title="Drag to resize, double-click for equal sizes"
        onpointerdown={(e) => dragDivider(e, activeTab.id, divider)}
        ondblclick={() => resizeSplit(activeTab.id, divider.id, 0.5)}
        onkeydown={(e) => dividerKey(e, activeTab.id, divider)}
      ></div>
    {/each}
  {/if}

  {#if preview}<div class="drop-preview" style={preview}></div>{/if}
</div>

{#if $terminalDrag}
  <div class="drag-label" style="left: {$terminalDrag.x + 12}px; top: {$terminalDrag.y + 12}px">{$terminalDrag.label}</div>
{/if}

<style>
  .terminal-view-container {
    width: 100%;
    /* Fill remaining height (100vh - TitleBar height) */
    height: calc(100vh - 38px);
    background-color: var(--bg);
    position: relative;
    overflow: hidden;
  }

  .pane { position: absolute; display: flex; flex-direction: column; }
  .pane.hidden { display: none; }
  .pane-body { flex: 1; min-height: 0; }

  .pane-header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    height: 24px;
    padding-right: 4px;
    background: var(--bg-panel);
    border-top: 2px solid transparent;
    color: var(--text-muted);
    font-size: 11px;
    user-select: none;
  }
  .pane-header.active { border-top-color: var(--border-focus); color: var(--text-main); }

  .pane-header button {
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .pane-name { flex: 1; min-width: 0; height: 100%; padding: 0 8px; overflow: hidden; text-align: left; text-overflow: ellipsis; white-space: nowrap; }
  .pane-btn { flex: none; display: flex; align-items: center; justify-content: center; width: 20px; height: 18px; padding: 0; border-radius: 3px; opacity: 0.75; }
  .pane-btn:hover { background: var(--hover-bg); color: var(--text-main); opacity: 1; }
  .pane-btn.close:hover { background: #cc3333; color: white; }

  /* A thin line that's easier to grab than it looks. */
  .divider { position: absolute; z-index: 5; outline: none; touch-action: none; }
  .divider.row { width: 9px; margin-left: -5px; cursor: col-resize; }
  .divider.column { height: 9px; margin-top: -5px; cursor: row-resize; }
  .divider::after { content: ''; position: absolute; background: color-mix(in srgb, var(--text-muted) 45%, transparent); }
  .divider.row::after { inset: 0 4px; }
  .divider.column::after { inset: 4px 0; }
  .divider:hover::after, .divider:focus-visible::after, .divider.dragging::after { background: var(--border-focus); }
  .divider.row:hover::after, .divider.row:focus-visible::after, .divider.row.dragging::after { inset: 0 3px; }
  .divider.column:hover::after, .divider.column:focus-visible::after, .divider.column.dragging::after { inset: 3px 0; }

  .drop-preview {
    position: absolute;
    z-index: 6;
    box-sizing: border-box;
    border: 2px solid var(--border-focus);
    background: color-mix(in srgb, var(--border-focus) 25%, transparent);
    pointer-events: none;
  }
  .drag-label {
    position: fixed;
    z-index: 10001;
    max-width: 220px;
    padding: 4px 10px;
    overflow: hidden;
    border: 1px solid var(--border-focus);
    border-radius: 4px;
    background: var(--bg-panel);
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.35);
    color: var(--text-main);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
