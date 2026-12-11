<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { Terminal } from "xterm";
  import { FitAddon } from "xterm-addon-fit";
  import "xterm/css/xterm.css";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  
  // Stores
  import { closePane, goToPane, markTerminalReady, noteTerminalFolder, noteTerminalOutput, setActivePane, splitTerminal, terminalFocus } from '$lib/stores/terminalStore';
  import { currentView } from '$lib/stores/viewStore';
  import { settings } from '$lib/stores/settingsStore';
  import { get } from 'svelte/store';
  import { theme, activeThemeColors } from '$lib/stores/theme';

  export let terminalId: string;
  export let profile: string = "pwsh";
  /** The folder to start in, if not the home folder. */
  export let folder: string | undefined = undefined;
  /** Whether its tab is the one that's showing. */
  export let visible: boolean = true;
  /** Whether it's the one to type in, of those in its tab. */
  export let focused: boolean = true;
  /** Whether there are others in its tab. */
  export let split: boolean = false;

  let terminalContainer: HTMLDivElement;
  let term: Terminal;
  let fitAddon: FitAddon;
  let unlisten: UnlistenFn;
  let unsubscribeTheme: () => void;
  let resizeObserver: ResizeObserver;
  let resizeTimer: ReturnType<typeof setTimeout>;
  /** The size the shell was last told, as "rows,columns". */
  let shellSize = '';
  let closed = false;
  const pathRegex = /PS\s+([A-Z]:\\[^>]*)>/;
   
  // 1. UPDATED THEME COLORS
  const themeColors = {
    dark: { 
      background: '#1e1e1e', 
      foreground: '#cccccc', 
      cursor: '#ffffff', 
      cursorAccent: '#000000', 
      selectionBackground: 'rgba(255, 255, 255, 0.3)' 
    },
    light: { 
      background: '#ffffff', 
      foreground: '#333333', 
      cursor: '#000000', 
      cursorAccent: '#ffffff', 
      selectionBackground: 'rgba(0, 0, 0, 0.3)' 
    },
    dracula: { 
      background: '#282a36', 
      foreground: '#f8f8f2', 
      cursor: '#f8f8f2', 
      cursorAccent: '#282a36', 
      selectionBackground: 'rgba(255, 121, 198, 0.3)' 
    },
    monokai: { 
      background: '#272822', 
      foreground: '#f8f8f2', 
      cursor: '#f8f8f2', 
      cursorAccent: '#272822', 
      selectionBackground: 'rgba(166, 226, 46, 0.3)' 
    }
  };

  /** The colors for whichever theme is in use. */
  function terminalTheme(name: string, custom: Record<string, string> | null) {
    if (custom) {
      return {
        background: custom['--bg-main'],
        foreground: custom['--text-main'],
        cursor: custom['--text-main'],
        cursorAccent: custom['--bg-main'],
        selectionBackground: custom['--selection'],
      };
    }
    return themeColors[name as keyof typeof themeColors] || themeColors.dark;
  }

  async function fitAndResize() {
    if (!fitAddon || !term || !terminalContainer || terminalContainer.clientHeight === 0) return;
    try {
      fitAddon.fit();
      const { rows, cols } = term;
      // The shell may draw its screen again each time, so only when it's a different size.
      if (shellSize === `${rows},${cols}`) return;
      shellSize = `${rows},${cols}`;
      await invoke("resize_terminal", { id: terminalId, rows, cols });
    } catch (err) {
      console.error("Failed to resize PTY:", err);
    }
  }

  // 2. REACTIVE TAB SWITCHING
  $: if (visible && $currentView === 'terminal' && term && fitAddon) {
    setTimeout(fitAndResize, 50);
  }
  $: if (focused && visible && $currentView === 'terminal' && term) {
    setTimeout(() => {
      if (focused && visible && !closed) term.focus();
    }, 50);
  }

  // 3. REACTIVE SETTINGS (Font/Cursor)
  $: if (term && $settings) {
    term.options.fontSize = $settings.termFontSize;
    term.options.cursorStyle = $settings.termCursorStyle;
    // Trigger resize if font changes to keep layout correct
    setTimeout(() => fitAndResize(), 10);
  }

  /** Looks for PowerShell's prompt on the line the cursor is on, which a narrow terminal can have wrapped. */
  function detectPathChange() {
    const buffer = term.buffer.active;
    let row = buffer.baseY + buffer.cursorY;
    let line = buffer.getLine(row)?.translateToString(true) ?? '';
    while (row > 0 && buffer.getLine(row)?.isWrapped) {
      row--;
      line = (buffer.getLine(row)?.translateToString(false) ?? '') + line;
    }
    const match = line.match(pathRegex);
    if (match) noteTerminalFolder(terminalId, match[1].trim());
  }

  const SIDES = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down' } as const;

  /** The shortcuts for splits, which are the ones Windows Terminal uses. */
  function handleSplitKey(event: KeyboardEvent): boolean {
    const { ctrlKey, altKey, shiftKey, code, key } = event;
    let action: (() => void) | undefined;
    if (altKey && shiftKey && !ctrlKey) {
      // Where + and - are depends on the keyboard.
      if (key === '+' || code === 'Equal' || code === 'NumpadAdd') action = () => splitTerminal('row');
      else if (key === '-' || key === '_' || code === 'Minus' || code === 'NumpadSubtract') action = () => splitTerminal('column');
    } else if (split && altKey && !shiftKey && !ctrlKey && code in SIDES) {
      action = () => goToPane(SIDES[code as keyof typeof SIDES]);
    } else if (split && ctrlKey && shiftKey && !altKey && code === 'KeyW') {
      action = () => closePane(terminalId);
    }
    if (!action) return false;
    event.preventDefault();
    if (event.type === 'keydown' && !event.repeat) action();
    return true;
  }

  onMount(async () => {

    term = new Terminal({
      cursorBlink: true,
      // Cascadia Mono ships with Windows 11; Consolas is the fallback on older Windows.
      fontFamily: '"Cascadia Mono", Consolas, monospace',
      // Load initial settings
      fontSize: $settings.termFontSize,
      cursorStyle: $settings.termCursorStyle,
      theme: terminalTheme($theme, $activeThemeColors), 
      allowTransparency: true,
      macOptionIsMeta: true,
      scrollback: 1000,
    });

    fitAddon = new FitAddon();
    term.loadAddon(fitAddon);

    // CLIPBOARD & KEY HANDLERS
    term.attachCustomKeyEventHandler((event) => {
        if (handleSplitKey(event)) return false;
        if (event.ctrlKey && event.shiftKey && event.code === 'KeyC') {
            if (event.type === 'keydown') {
              const selection = term.getSelection();
              if (selection) {
                navigator.clipboard.writeText(selection);
              }
              event.preventDefault(); 
            }
            return false;
        }
        if (event.ctrlKey && event.shiftKey && event.code === 'KeyV') {
            if (event.type === 'keydown') {
              navigator.clipboard.readText().then(text => {
                term.paste(text);
              });
              event.preventDefault();
            }
            return false;
        }
        if (event.code === 'Tab') {
            event.preventDefault();
            return true;
        }
        return true;
    });

    if (terminalContainer) {
      term.open(terminalContainer);
      term.textarea?.addEventListener('focus', () => setActivePane(terminalId));
      terminalFocus.set(terminalId, () => {
        term.scrollToBottom();
        term.focus();
      });
      setTimeout(() => fitAndResize(), 100);
    }

    unlisten = await listen<string>(`terminal-output-${terminalId}`, (event) => {
      term.write(event.payload, () => {
        if (!closed) detectPathChange();
      });
      noteTerminalOutput(terminalId, event.payload);
    });
    if (closed) {
      unlisten();
      return;
    }

    try {
      // 4. SHELL PATH LOGIC
      // If profile is 'default', load the path from settings. 
      // Otherwise use the requested profile (e.g. 'pwsh', 'wsl')
      let profileToLaunch = profile;
      if (profile === 'default') {
        profileToLaunch = $settings.termShellPath;
      }

      await invoke("spawn_terminal", { id: terminalId, profile: profileToLaunch, folder });
      if (closed) {
        // Its tab was closed while the shell was starting, when there was nothing to close yet.
        invoke("close_terminal", { id: terminalId });
        return;
      }
      // There was no shell to tell until now.
      shellSize = '';
      markTerminalReady(terminalId);
    } catch (err) {
      console.error("Failed to spawn terminal:", err);
      term.write(`\r\n\x1b[31mError: ${err}\x1b[0m\r\n`);
    }

    // Once the size has settled, so that dragging doesn't wrap the text again at every step.
    resizeObserver = new ResizeObserver(() => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(fitAndResize, 60);
    });
    if (terminalContainer?.parentElement) resizeObserver.observe(terminalContainer.parentElement);
    
    term.onData((data) => {
      invoke("write_to_terminal", { id: terminalId, data });
    });

    // 5. THEME SUBSCRIPTION
    const showTheme = () => {
      if (term) term.options.theme = terminalTheme(get(theme), get(activeThemeColors));
    };
    const stopTheme = theme.subscribe(showTheme);
    const stopColors = activeThemeColors.subscribe(showTheme);
    unsubscribeTheme = () => {
      stopTheme();
      stopColors();
    };
  });

  onDestroy(() => {
    closed = true;
    terminalFocus.delete(terminalId);
    clearTimeout(resizeTimer);
    if (unlisten) unlisten();
    if (unsubscribeTheme) unsubscribeTheme();
    if (resizeObserver) resizeObserver.disconnect();
    if (term) term.dispose();
  });
</script>

<div class="terminal-wrapper" class:split>
  <div class="terminal-container" bind:this={terminalContainer}></div>
</div>

<style>
  .terminal-wrapper { 
    height: 100%; 
    width: 100%; 
    padding: 6px 0 60px 8px; 
    box-sizing: border-box;
    overflow: hidden; 
    /* Important: Use variable so background matches theme instantly */
    background-color: var(--bg-primary); 
  }

  /* Where every row counts. */
  .terminal-wrapper.split { padding-bottom: 6px; }

  .terminal-container { 
    height: 100%; 
    width: 100%; 
    overflow: hidden;
  }

  :global(.xterm-screen) { padding: 0 !important; margin: 0 !important; }
  :global(.xterm-viewport) { overflow-y: auto !important; }
  
  :global(.xterm-viewport::-webkit-scrollbar) { width: 8px; }
  :global(.xterm-viewport::-webkit-scrollbar-track) { background: transparent; }
  :global(.xterm-viewport::-webkit-scrollbar-thumb) {
    background-color: var(--border);
    border-radius: 4px;
    border: 2px solid var(--bg-primary);
  }
  :global(.xterm-viewport::-webkit-scrollbar-thumb:hover) { background-color: #888; }
</style>