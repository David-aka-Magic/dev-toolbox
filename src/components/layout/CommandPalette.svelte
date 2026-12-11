<script lang="ts">
  import { tick } from 'svelte';
  import { get } from 'svelte/store';
  import {
    paletteOpen,
    recentCommands,
    rememberCommand,
    searchCommands,
    toolCommands,
    type Command,
  } from '$lib/stores/commandStore';
  import { DEV_UTILITIES } from '$lib/devutils/tools';
  import { isSettingsOpen, settings, settingsSection } from '$lib/stores/settingsStore';
  import { createTerminal, splitTerminal } from '$lib/stores/terminalStore';
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { places } from '$lib/stores/placesStore';
  import { theme, themeOptions } from '$lib/stores/theme';
  import { openNote, vaultNotes } from '$lib/stores/vaultStore';
  import { currentView, devUtilsTool } from '$lib/stores/viewStore';
  import { noteName } from '$lib/utils/vaultLinks';
  import { SETTINGS_SECTIONS } from './SettingsSidebar.svelte';

  const MAX_RESULTS = 50;

  let query = $state('');
  let selected = $state(0);
  let usingKeyboard = true;
  /** Where the cursor was, to put it back on the way out. */
  let returnFocus: HTMLElement | null = null;

  function goTo(view: string) {
    $isSettingsOpen = false;
    $currentView = view;
  }

  const baseCommands = $derived<Command[]>([
    ...$settings.navItems.map((item) => ({
      id: `tool:${item.id}`,
      title: item.label,
      group: 'Go to',
      keywords: 'tool open',
      run: () => goTo(item.id),
    })),
    ...$places.map((place) => ({
      id: `place:${place.id}`,
      title: place.name,
      group: 'File Manager',
      keywords: place.id === 'recycle-bin' ? 'trash deleted files restore' : 'open folder files',
      run: () => {
        goTo('files');
        fileTabs.updateActivePath(place.path);
      },
    })),
    {
      id: 'terminal:new',
      title: 'New terminal tab',
      group: 'Terminal',
      keywords: 'shell console',
      run: () => {
        goTo('terminal');
        createTerminal();
      },
    },
    {
      id: 'terminal:split-right',
      title: 'Split terminal to the right',
      group: 'Terminal',
      keywords: 'shell console pane side by side screen',
      run: () => {
        goTo('terminal');
        splitTerminal('row');
      },
    },
    {
      id: 'terminal:split-below',
      title: 'Split terminal below',
      group: 'Terminal',
      keywords: 'shell console pane down screen',
      run: () => {
        goTo('terminal');
        splitTerminal('column');
      },
    },
    ...DEV_UTILITIES.map((tool) => ({
      id: `utility:${tool.id}`,
      title: tool.name,
      group: 'Dev Utilities',
      keywords: tool.hint,
      run: () => {
        $devUtilsTool = tool.id;
        goTo('utils');
      },
    })),
    ...SETTINGS_SECTIONS.map((section) => ({
      id: `settings:${section.id}`,
      title: `${section.label} settings`,
      group: 'Settings',
      keywords: 'preferences options',
      run: () => {
        $settingsSection = section.id;
        $isSettingsOpen = true;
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
  ]);

  // There can be a lot of notes, so they only come up in a search. The vault is only
  // read once it's been opened, so nothing is created in Documents by searching here.
  const noteCommands = $derived<Command[]>(
    $vaultNotes
      .filter((note) => note.content !== null)
      .map((note) => ({
        id: `note:${note.path}`,
        title: noteName(note.path),
        group: 'Vault notes',
        keywords: note.path,
        run: async () => {
          goTo('vault');
          await openNote(note.path);
        },
      })),
  );

  const hereCommands = $derived($toolCommands[$currentView] ?? []);

  /** What's on the list, with the heading to show above any that start a new group. */
  const rows = $derived.by(() => {
    const words = query.trim();
    if (words) {
      return searchCommands(words, [...hereCommands, ...baseCommands, ...noteCommands])
        .slice(0, MAX_RESULTS)
        .map((command) => ({ command, heading: null as string | null, label: command.group }));
    }
    const everything = [...hereCommands, ...baseCommands, ...noteCommands];
    const recent = $recentCommands
      .map((id) => everything.find((command) => command.id === id))
      .filter((command): command is Command => !!command);
    const recentIds = new Set(recent.map((command) => command.id));
    const listed: { command: Command; group: string }[] = [
      ...recent.map((command) => ({ command, group: 'Recent' })),
      ...[...hereCommands, ...baseCommands]
        .filter((command) => !recentIds.has(command.id))
        .map((command) => ({ command, group: command.group })),
    ];
    return listed.map(({ command, group }, i) => ({
      command,
      heading: i === 0 || listed[i - 1].group !== group ? group : null,
      label: null as string | null,
    }));
  });

  /** Back to wherever the cursor was, so that a command acts there and Esc changes nothing. */
  function close() {
    $paletteOpen = false;
    query = '';
    selected = 0;
    usingKeyboard = true;
    returnFocus?.focus();
    returnFocus = null;
  }

  async function run(command: Command) {
    close();
    rememberCommand(command.id);
    await tick();
    try {
      await command.run();
    } catch (e) {
      console.error(`Command failed: ${command.title}`, e);
    }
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
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      usingKeyboard = true;
      if (rows.length) selected = (selected + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const row = rows[selected];
      if (row) run(row.command);
    } else if (e.key === 'Tab') {
      e.preventDefault(); // There's only the box to be in.
    }
  }

  function focusOnOpen(input: HTMLInputElement) {
    returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    input.focus();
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
    <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette">
      <input
        type="text"
        placeholder="Go to a tool, setting, theme or note"
        spellcheck="false"
        autocomplete="off"
        role="combobox"
        aria-expanded="true"
        aria-controls="command-list"
        aria-activedescendant={rows[selected] ? `command-${selected}` : undefined}
        bind:value={query}
        oninput={() => {
          selected = 0;
          usingKeyboard = true;
        }}
        use:focusOnOpen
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
              selected = i;
            }}
            onclick={() => run(row.command)}
          >
            <span class="title">{row.command.title}</span>
            {#if row.label}
              <span class="group">{row.label}</span>
            {/if}
            {#if row.command.shortcut}
              <kbd>{row.command.shortcut}</kbd>
            {/if}
          </button>
        {:else}
          <div class="none">Nothing matches “{query.trim()}”.</div>
        {/each}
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
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .group { flex: none; font-size: 11px; color: var(--text-muted); }
  kbd {
    flex: none;
    font-family: inherit;
    font-size: 11px;
    color: var(--text-muted);
  }
  .none { padding: 28px 10px; font-size: 13px; color: var(--text-muted); text-align: center; }
</style>
