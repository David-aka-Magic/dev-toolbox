<script lang="ts">
  import { iconPaths } from '$lib/navIcons';
  import { tick } from 'svelte';
  import { currentView } from '$lib/stores/viewStore';
  import { isSettingsOpen, settings } from '$lib/stores/settingsStore';
  import { paletteOpen } from '$lib/stores/commandStore';

  // A tool's button can be held and dragged up or down to move it. Alt+Up and Alt+Down
  // move the one that has focus. Hidden tools keep their places in the order.
  //
  // While dragging, nothing is put in a new place: the held button follows the mouse and
  // the ones it passes slide out of its way. The order only changes when it's let go.
  // Moving the held button in the page would lose hold of the mouse.

  /** How long a button is held before it can be dragged. Moving the mouse far enough starts it sooner. */
  const HOLD_MS = 300;
  const MOVE_TO_DRAG = 6;
  /** Nearer the top or bottom of the bar than this, it scrolls while dragging. */
  const EDGE = 24;

  let toolsEl = $state<HTMLDivElement>();
  /** The drag going on: which button, where it started and where it would go if let go now. */
  let drag = $state<{ id: string; from: number; to: number; offset: number } | null>(null);

  let press: { id: string; pointerId: number; y: number; scroll: number; timer: ReturnType<typeof setTimeout>; button: HTMLButtonElement } | null = null;
  /** The middle of each place in the bar when the drag began, measured from the top of its content. */
  let slots: number[] = [];
  /** A drag ends with the mouse let go over the button, which would otherwise count as a click. */
  let swallowClick = false;

  const visible = $derived($settings.navItems.filter((item) => item.visible));

  /** How far the button at `index` is moved while dragging. */
  function shift(index: number): number {
    if (!drag) return 0;
    const { from, to, offset } = drag;
    if (index === from) return offset;
    if (from < to && index > from && index <= to) return slots[index - 1] - slots[index];
    if (to < from && index >= to && index < from) return slots[index + 1] - slots[index];
    return 0;
  }

  /** Puts the visible tools in `order`, leaving the hidden ones where they are. */
  function saveOrder(order: string[]) {
    settings.update((s) => {
      const byId = new Map(s.navItems.map((item) => [item.id, item]));
      let next = 0;
      const navItems = s.navItems.map((item) => (item.visible ? byId.get(order[next++]) ?? item : item));
      return { ...s, navItems };
    });
  }

  function onPointerDown(e: PointerEvent, id: string) {
    if (e.button !== 0 || !toolsEl) return;
    swallowClick = false;
    const button = e.currentTarget as HTMLButtonElement;
    press = { id, pointerId: e.pointerId, y: e.clientY, scroll: toolsEl.scrollTop, button, timer: setTimeout(startDrag, HOLD_MS) };
  }

  function startDrag() {
    if (!press || !toolsEl || drag) return;
    clearTimeout(press.timer);
    const top = toolsEl.getBoundingClientRect().top - toolsEl.scrollTop;
    slots = [...toolsEl.querySelectorAll<HTMLElement>('button[data-tool]')].map((el) => {
      const rect = el.getBoundingClientRect();
      return rect.top + rect.height / 2 - top;
    });
    const id = press.id;
    const from = visible.findIndex((item) => item.id === id);
    if (from < 0) return;
    drag = { id, from, to: from, offset: 0 };
    try {
      press.button.setPointerCapture(press.pointerId);
    } catch {
      // The pointer is already gone; the drag ends with the next event.
    }
  }

  function onPointerMove(e: PointerEvent) {
    if (!press || e.pointerId !== press.pointerId || !toolsEl) return;
    if (!drag) {
      if (Math.abs(e.clientY - press.y) < MOVE_TO_DRAG) return;
      startDrag();
      if (!drag) return;
    }
    const box = toolsEl.getBoundingClientRect();
    if (e.clientY < box.top + EDGE) toolsEl.scrollTop -= 8;
    else if (e.clientY > box.bottom - EDGE) toolsEl.scrollTop += 8;

    const { from } = drag;
    // Kept within the bar, from the first place to the last.
    const offset = Math.min(
      Math.max(e.clientY - press.y + toolsEl.scrollTop - press.scroll, slots[0] - slots[from]),
      slots[slots.length - 1] - slots[from],
    );
    const middle = slots[from] + offset;
    let to = 0;
    slots.forEach((slot, i) => {
      if (Math.abs(slot - middle) < Math.abs(slots[to] - middle)) to = i;
    });
    drag = { ...drag, to, offset };
  }

  function endPress(e: PointerEvent, keep: boolean) {
    if (!press || e.pointerId !== press.pointerId) return;
    clearTimeout(press.timer);
    if (drag && keep) {
      const order = visible.map((item) => item.id);
      const [moved] = order.splice(drag.from, 1);
      order.splice(drag.to, 0, moved);
      if (drag.to !== drag.from) saveOrder(order);
      swallowClick = true;
    }
    press = null;
    drag = null;
  }

  function onClick(id: string) {
    if (swallowClick) {
      swallowClick = false;
      return;
    }
    $currentView = id;
  }

  function onKeyDown(e: KeyboardEvent, id: string) {
    if (e.key === 'Escape' && press) {
      clearTimeout(press.timer);
      press = null;
      drag = null;
      swallowClick = true;
      return;
    }
    if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    e.preventDefault();
    const order = visible.map((item) => item.id);
    const from = order.indexOf(id);
    const to = from + (e.key === 'ArrowUp' ? -1 : 1);
    if (to < 0 || to >= order.length) return;
    [order[from], order[to]] = [order[to], order[from]];
    saveOrder(order);
    // The button is drawn again in its new place; keep the focus on it.
    tick().then(() => toolsEl?.querySelector<HTMLElement>(`button[data-tool="${id}"]`)?.focus());
  }

</script>

<!-- Let go somewhere else before the hold was up: it isn't a drag after all. -->
<svelte:window onpointermove={onPointerMove} onpointerup={(e) => endPress(e, true)} onpointercancel={(e) => endPress(e, false)} />

<div class="navbar">
  <div class="tools" class:dragging={drag} bind:this={toolsEl}>
    {#each visible as item, i (item.id)}
      <button
        data-tool={item.id}
        class:active={$currentView === item.id}
        class:held={drag?.id === item.id}
        style:transform={drag ? `translateY(${shift(i)}px)${drag.id === item.id ? ' scale(1.08)' : ''}` : null}
        onclick={() => onClick(item.id)}
        onpointerdown={(e) => onPointerDown(e, item.id)}
        onkeydown={(e) => onKeyDown(e, item.id)}
        title="{item.label} (hold and drag to move it)"
      >
        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          {@html iconPaths[item.id] ?? ''}
        </svg>
      </button>
    {/each}
  </div>

  <button
    class="pinned"
    onclick={() => ($paletteOpen = true)}
    title="Command palette (Ctrl+K)"
  >
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
      <circle cx="11" cy="11" r="7"></circle>
      <line x1="21" y1="21" x2="16" y2="16"></line>
    </svg>
  </button>

  <button
    class="pinned settings-btn"
    onclick={() => ($isSettingsOpen = true)}
    title="Settings"
  >
    <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
      <circle cx="12" cy="12" r="3"></circle>
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"></path>
    </svg>
  </button>
</div>

<style>
  .navbar {
    width: 48px;
    height: 100%;
    background: var(--bg-header);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding-top: 10px;
    padding-bottom: 30px;
    gap: 10px;
    transition: background 0.3s;
    box-sizing: border-box;
  }

  /* Scrolls when the tools don't fit; Settings stays pinned below. The rail is too
     narrow for a scrollbar, so it's hidden: the mouse wheel and Tab still work. */
  .tools {
    flex: 1;
    min-height: 0;
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    overflow-x: hidden;
    overflow-y: auto;
    scrollbar-width: none;
  }

  .tools button {
    flex-shrink: 0;
  }

  button {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 10px;
    border-radius: 4px;
    display: flex;
    justify-content: center;
    align-items: center;
    transition: color 0.2s;
  }

  button:hover {
    color: var(--text-main);
    background: var(--hover-bg);
  }

  button.active {
    color: var(--border-focus);
    border-left: 3px solid var(--border-focus);
    background: var(--hover-bg);
  }

  .pinned {
    flex-shrink: 0;
  }

  /* While a button is dragged, the others don't light up as the mouse passes over them. */
  .tools.dragging {
    cursor: grabbing;
    user-select: none;
  }
  /* The others slide out of the way. When it's let go this is gone at once, so nothing
     slides back as the buttons are put in their new places. */
  .tools.dragging button:not(.held) {
    transition: color 0.2s, transform 0.15s ease;
  }
  .tools.dragging button:not(.held) {
    pointer-events: none;
  }
  .tools.dragging button:not(.held):hover {
    background: transparent;
  }
  button.held {
    cursor: grabbing;
    color: var(--text-main);
    background: var(--hover-bg);
    box-shadow: 0 0 0 1px var(--border-focus), 0 4px 10px rgba(0, 0, 0, 0.35);
    position: relative;
    z-index: 1;
  }

  /* Closer together in a lower window, so that all the tools still fit. */
  @media (max-height: 920px) {
    .navbar { padding-bottom: 10px; }
    .navbar, .tools { gap: 2px; }
  }
  @media (max-height: 760px) {
    button { padding-top: 7px; padding-bottom: 7px; }
  }
</style>
