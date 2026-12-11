<script lang="ts">
  import { tick } from 'svelte';
  import { get, readable } from 'svelte/store';
  import { baseCommands, searchedCommands } from '$lib/commands/baseCommands';
  import { goTo } from '$lib/commands/goTo';
  import { pathCommands } from '$lib/commands/projects';
  import {
    EVERYWHERE,
    paletteOpen,
    recentCommands,
    rememberCommand,
    searchCommands,
    toolCommands,
    type Command,
    type Step,
  } from '$lib/stores/commandStore';
  import { refreshDocker } from '$lib/stores/dockerStore';
  import { hideNotice, notice, type Notice } from '$lib/stores/noticeStore';
  import { currentView } from '$lib/stores/viewStore';
  import { showMessage } from '$lib/utils/confirmDialog';

  const MAX_RESULTS = 50;
  const PAGE = 8;
  /** Where typing goes in a tool that's gone to from here. */
  const TYPING_PLACES: Record<string, string> = {
    editor: '.ProseMirror',
    vault: '.pane.focused .cm-content',
    sql: 'textarea',
    api: 'input[type="text"]',
  };

  let query = $state('');
  /** The one picked with the arrows or mouse. Until then it's the first. */
  let pickedId = $state('');
  let usingKeyboard = true;
  /** Where the cursor was, to put it back on the way out. */
  let returnFocus: HTMLElement | null = null;
  /** The commands that led to what's being asked now, with what was typed to find them. */
  let path = $state.raw<{ command: Command; step: Step; query: string; pickedId: string }[]>([]);

  const step = $derived(path.at(-1)?.step);
  const stepTitle = $derived(typeof step?.title === 'object' ? step.title : readable(step?.title ?? ''));
  const stepList = $derived(step?.list ?? readable<Command[]>([]));

  /** A tool's command needs the tool to be on screen, which it may not be yet. */
  function inTool(view: string, command: Command): Command {
    if (command.next) return command;
    return {
      ...command,
      run: async () => {
        goTo(view);
        await tick();
        // Some tools have other commands by now, for what they show when they're opened.
        const current = get(toolCommands)[view]?.find((other) => other.id === command.id) ?? command;
        return current.run?.();
      },
    };
  }

  const hereCommands = $derived(($toolCommands[$currentView] ?? []).map((command) => inTool($currentView, command)));
  const otherCommands = $derived([
    ...Object.entries($toolCommands)
      .filter(([view]) => view !== $currentView && view !== EVERYWHERE)
      .flatMap(([view, commands]) => commands.filter((command) => command.anywhere).map((command) => inTool(view, command))),
    ...($toolCommands[EVERYWHERE] ?? []),
  ]);
  /** What the notice in the corner offered when this was opened, as its button is out of reach of the keyboard. */
  let offered = $state.raw<Command | null>(null);

  const listed = $derived([...hereCommands, ...$baseCommands, ...otherCommands]);

  type Row = { command: Command; heading: string | null; label?: string };

  /** With the ones of a group together, under its name. */
  function grouped(commands: Command[]): Row[] {
    const groups = new Map<string, Command[]>();
    for (const command of commands) {
      const group = groups.get(command.group);
      if (group) group.push(command);
      else groups.set(command.group, [command]);
    }
    return [...groups].flatMap(([heading, all]) =>
      all.map((command, i) => ({ command, heading: i ? null : heading, label: command.detail })),
    );
  }

  const rows = $derived.by((): Row[] => {
    const words = query.trim();
    if (step) {
      const commands = Array.isArray($stepList) ? $stepList : [];
      if (!words) return grouped(commands.slice(0, MAX_RESULTS));
      return [...(step.typed?.(words) ?? []), ...searchCommands(words, commands)]
        .slice(0, MAX_RESULTS)
        .map((command) => ({ command, heading: null, label: command.detail }));
    }
    if (words) {
      return [...pathCommands(words), ...searchCommands(words, [...(offered ? [offered] : []), ...listed, ...$searchedCommands])]
        .slice(0, MAX_RESULTS)
        .map((command) => ({ command, heading: null, label: [command.detail, command.group].filter(Boolean).join(' · ') }));
    }
    const everything = [...listed, ...$searchedCommands];
    const recent = $recentCommands
      .map((id) => everything.find((command) => command.id === id))
      .filter((command): command is Command => !!command);
    return [
      ...(offered ? grouped([offered]) : []),
      ...recent.map((command, i) => ({ command, heading: i ? null : 'Recent', label: command.detail })),
      ...grouped(listed.filter((command) => !recent.includes(command))),
    ];
  });

  const selected = $derived(Math.max(0, rows.findIndex((row) => row.command.id === pickedId)));

  /** What to say when there's nothing to pick. */
  const nothing = $derived.by(() => {
    if (step && $stepList === null) return 'Looking…';
    if (step && typeof $stepList === 'string') return $stepList;
    return query.trim() ? `Nothing matches “${query.trim()}”.` : 'Nothing here yet.';
  });

  function ask(words: string, picked = '') {
    query = words;
    pickedId = picked;
    usingKeyboard = true;
  }

  function back() {
    const from = path.at(-1);
    if (!from) return;
    path = path.slice(0, -1);
    ask(from.query, from.pickedId);
  }

  /** Back to wherever the cursor was, so that a command acts there and Esc changes nothing. */
  function close() {
    $paletteOpen = false;
    path = [];
    ask('');
    returnFocus?.focus();
    returnFocus = null;
  }

  async function choose(command: Command) {
    if (command.next) {
      path = [...path, { command, step: command.next(), query, pickedId: command.id }];
      ask('');
      return;
    }
    // Something picked from a list is only remembered by itself if it can be found by itself.
    const known = !path.length || [...listed, ...$searchedCommands].some((other) => other.id === command.id);
    if (command !== offered) rememberCommand(known ? command.id : path[0].command.id);
    close();
    await tick();
    try {
      const work = command.run();
      await tick();
      settleFocus();
      await work;
      await tick();
      settleFocus();
    } catch (e) {
      console.error(`Command failed: ${command.title}`, e);
      showMessage(e instanceof Error ? e.message : String(e), { title: command.title.replace(/…$/, '') });
    }
  }

  /**
   * Puts the cursor in what a command has opened, unless that did so itself, so that the
   * keyboard works there right away. What had it before may be out of sight now.
   */
  function settleFocus() {
    if (get(paletteOpen)) return;
    const now = document.activeElement;
    // A window that's fading away is inert, and would take the focus with it.
    const visible = (el: Element) => el.checkVisibility({ visibilityProperty: true }) && !el.closest('[inert]');
    const windows = [...document.querySelectorAll<HTMLElement>('.modal-window, dialog[open]')].filter(visible);
    const modal = windows.at(-1);
    if (modal) {
      if (modal.contains(now)) return;
      const fields = [...modal.querySelectorAll<HTMLElement>('input, textarea, select, .content button, .content [tabindex="0"], footer button')];
      fields.find((field) => visible(field) && !field.matches(':disabled'))?.focus();
      return;
    }
    if (now && now !== document.body && visible(now)) return;
    const view = document.querySelector<HTMLElement>(`[data-view="${$currentView}"]`);
    const place = TYPING_PLACES[$currentView];
    const typing = place ? [...(view?.querySelectorAll<HTMLElement>(place) ?? [])].find(visible) : undefined;
    (typing ?? view)?.focus({ preventScroll: true });
  }

  // This goes ahead of the shortcuts of the tools and the terminal, and while the palette
  // is open it keeps every key from them, so that Ctrl+N or Esc can't act behind it.
  function onWindowKeydown(e: KeyboardEvent) {
    const isOpen = get(paletteOpen);
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      e.stopImmediatePropagation();
      if (isOpen) close();
      else $paletteOpen = true;
      return;
    }
    if (!isOpen) return;
    e.stopImmediatePropagation();
    if (e.isComposing) return;
    const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: PAGE, PageUp: -PAGE };
    if (e.key === 'Escape') {
      e.preventDefault();
      if (path.length) back();
      else close();
    } else if (e.key === 'Backspace' && !query && path.length) {
      e.preventDefault();
      // Held to empty the box, it stops there.
      if (!e.repeat) back();
    } else if (moves[e.key]) {
      e.preventDefault();
      usingKeyboard = true;
      if (!rows.length) return;
      const to = selected + moves[e.key];
      // The arrows go round, a page stops at the end.
      const next = Math.abs(moves[e.key]) === 1 ? (to + rows.length) % rows.length : Math.min(rows.length - 1, Math.max(0, to));
      pickedId = rows[next].command.id;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      // Still held from the last one, it mustn't pick what that led to.
      if (!e.repeat && rows[selected]) choose(rows[selected].command);
    } else if (e.key === 'Tab') {
      e.preventDefault(); // There's only the box to be in.
    }
  }

  /** As its button does: what it offers is only to be done once. */
  function actOn(shown: Notice) {
    if (get(notice) === shown) hideNotice();
    return shown.action?.run();
  }

  function onOpen(input: HTMLInputElement) {
    returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    input.focus();
    const shown = get(notice);
    const action = shown?.action;
    offered = action
      ? { id: 'notice', title: action.label, group: 'Just now', detail: [shown.text, shown.about].filter(Boolean).join(' '), run: () => actOn(shown) }
      : null;
    // Containers can be searched from here, and may have been started or stopped since.
    refreshDocker();
  }

  function keepInView(node: HTMLElement, active: boolean) {
    const update = (isActive: boolean) => {
      if (isActive && usingKeyboard) node.scrollIntoView({ block: 'nearest' });
    };
    update(active);
    return { update };
  }
</script>

<svelte:window onkeydowncapture={onWindowKeydown} />

{#if $paletteOpen}
  <div class="backdrop" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
    <div class="palette" role="dialog" aria-modal="true" aria-label={$stepTitle || 'Command palette'}>
      {#if step}
        <div class="step">
          <button tabindex="-1" title="Back (Esc)" aria-label="Back" onmousedown={(e) => e.preventDefault()} onclick={back}>‹</button>
          <span>{$stepTitle}</span>
        </div>
      {/if}
      <input
        type="text"
        placeholder={step?.placeholder ?? 'Type what you want to do, or where to go'}
        spellcheck="false"
        autocomplete="off"
        role="combobox"
        aria-expanded="true"
        aria-controls="command-list"
        aria-activedescendant={rows[selected] ? `command-${selected}` : undefined}
        bind:value={query}
        oninput={() => {
          pickedId = '';
          usingKeyboard = true;
        }}
        use:onOpen
      />
      <div class="list" id="command-list" role="listbox" aria-label="Commands">
        {#each rows as row, i (row.command.id)}
          {#if row.heading}
            <div class="heading" role="presentation">{row.heading}</div>
          {/if}
          <!-- The mouse going down mustn't take the cursor out of the box. -->
          <button
            id="command-{i}"
            class="row"
            class:selected={i === selected}
            role="option"
            aria-selected={i === selected}
            tabindex="-1"
            use:keepInView={i === selected}
            onmousedown={(e) => e.preventDefault()}
            onmousemove={() => {
              usingKeyboard = false;
              pickedId = row.command.id;
            }}
            onclick={() => choose(row.command)}
          >
            <span class="title">{row.command.title}</span>
            {#if row.label}
              <span class="group" title={row.label}>{row.label}</span>
            {/if}
            {#if row.command.shortcut}
              <kbd>{row.command.shortcut}</kbd>
            {/if}
          </button>
        {:else}
          <div class="none">{nothing}</div>
        {/each}
      </div>
      <div class="keys">
        <span><kbd>↑</kbd> <kbd>↓</kbd> move</span>
        <span><kbd>Enter</kbd> pick</span>
        <span><kbd>Esc</kbd> {step ? 'go back' : 'close'}</span>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 10000;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 12vh;
    background: rgba(0, 0, 0, 0.45);
  }
  .palette {
    display: flex;
    flex-direction: column;
    width: min(600px, 90vw);
    max-height: 66vh;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    box-shadow: 0 10px 32px rgba(0, 0, 0, 0.5);
    overflow: hidden;
  }
  .step {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 16px 0 8px;
    font-size: 12px;
    color: var(--text-muted);
    user-select: none;
  }
  .step button {
    width: 22px;
    height: 22px;
    padding: 0;
    font-size: 16px;
    line-height: 1;
    color: var(--text-muted);
    background: transparent;
    border: none;
    border-radius: 4px;
    cursor: pointer;
  }
  .step button:hover { background: var(--hover-bg); color: var(--text-main); }
  input {
    flex: none;
    padding: 12px 16px;
    font-size: 14px;
    color: var(--text-main);
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border);
    outline: none;
  }
  input::placeholder { color: var(--text-muted); }
  .list { flex: 1; min-height: 0; padding: 4px 6px 6px; overflow-y: auto; }
  .heading {
    padding: 10px 10px 4px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 10px;
    font-size: 13px;
    color: var(--text-main);
    text-align: left;
    background: transparent;
    border: none;
    border-radius: 4px;
    cursor: pointer;
  }
  .row.selected { background: var(--hover-bg); box-shadow: inset 2px 0 0 var(--border-focus); }
  .title, .group { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .title { flex: 1 0 auto; max-width: 100%; }
  /* A long folder gives way to the title. */
  .group { flex: 0 1 auto; min-width: 0; font-size: 11px; color: var(--text-muted); }
  kbd {
    flex: none;
    font-family: inherit;
    font-size: 11px;
    color: var(--text-muted);
  }
  .none { padding: 28px 10px; font-size: 13px; color: var(--text-muted); text-align: center; white-space: pre-wrap; }
  .keys {
    display: flex;
    flex: none;
    gap: 16px;
    padding: 7px 16px;
    font-size: 11px;
    color: var(--text-muted);
    border-top: 1px solid var(--border);
    user-select: none;
  }
  .keys kbd { padding: 1px 5px; font-size: 10px; border: 1px solid var(--border); border-radius: 3px; }
</style>
