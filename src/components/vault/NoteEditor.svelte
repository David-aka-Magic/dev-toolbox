<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { convertFileSrc, invoke } from '@tauri-apps/api/core';
  import { acceptCompletion, autocompletion, startCompletion, type Completion, type CompletionContext } from '@codemirror/autocomplete';
  import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
  import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
  import { HighlightStyle, syntaxHighlighting, syntaxTree } from '@codemirror/language';
  import { languages } from '@codemirror/language-data';
  import { Annotation, EditorState, Prec, Transaction } from '@codemirror/state';
  import { EditorView, keymap, placeholder } from '@codemirror/view';
  import { tags } from '@lezer/highlight';
  import { colorChange } from './colorText';
  import { leaveColor } from './leaveColor';
  import { fencedBlockAt, livePreview, linksChanged, syncFocus, type FileLinkInfo, type LivePreviewOptions } from './livePreview';
  import { today } from '$lib/stores/dailyNoteStore';
  import { settings } from '$lib/stores/settingsStore';
  import { isLightTheme } from '$lib/stores/theme';
  import { stickyNotes } from '$lib/stores/stickyNoteStore';
  import {
    putOnStickyNote, runVaultCode, setFocusedEditorAction, showStickyNote, stickyExists, stickyHolding, stickyTitle, stickyUrl, stickyWords,
  } from '$lib/stores/vaultStickyLinks';
  import { fileIcon } from '$lib/utils/fileIcons';
  import { fileLinkMarkdown, filePathFromUrl, pathName } from '$lib/utils/fileLinks';
  import {
    addEditorEdit, addEditorFlush, noteText, openNoteVersion, pendingLine, pictureToMove, pictureToView, saveAttachment, saveNote, vaultColors, vaultImages, vaultNotes,
    vaultRoot,
  } from '$lib/stores/vaultStore';
  import {
    collectTags, textColors, isHexColor, linkTargetFor, noteName, parentOf, resolveImage, resolveLink, textColorValue,
  } from '$lib/utils/vaultLinks';
  import { tasks } from '$lib/stores/plannerStore';
  import { openTask, sendItemToPlanner, taskChip } from '$lib/stores/vaultTaskLinks';
  import { derived, get } from 'svelte/store';
  import { syncedFolderOf } from '$lib/stores/teamServerStore';
  import { projects } from '$lib/stores/projectStore';
  import { confirmAction } from '$lib/utils/confirmDialog';

  const SAVE_DELAY_MS = 600;
  /** Marks a change that came from the file, so it doesn't need saving to it. */
  const fromFile = Annotation.define<boolean>();

  let {
    path,
    focused = false,
    openPaths = [],
    openLink,
    openUrl,
    openTag,
    onstatus,
    onerror,
  }: {
    /** The note to show, or null if this pane is showing something else. */
    path: string | null;
    focused?: boolean;
    /** The notes in this pane's tabs, whose undo history and cursor are kept. */
    openPaths?: string[];
    openLink: (target: string, toTheSide: boolean) => void;
    openUrl: (url: string) => void;
    openTag: (tag: string) => void;
    onstatus: (status: 'saved' | 'saving' | 'unsaved' | 'failed', error?: string) => void;
    onerror: (message: string) => void;
  } = $props();

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  let saveTimer: number | undefined;
  let waiting: { path: string; text: string } | null = null;
  /** The note in the editor right now. */
  let shown: string | null = null;
  /** Each open tab's text, undo history and cursor, for when it comes back to the front. */
  const saved = new Map<string, { state: EditorState; scroll: number }>();

  const allPaths = () => get(vaultNotes).map((note) => note.path);

  // ── Links to files and folders ───────────────────────────────────────────
  // Whether they exist is only known by asking, so links show as they are once the answer
  // arrives. It's asked again when a note opens or the app comes back into focus.

  const pathKinds = new Map<string, FileLinkInfo['kind']>();
  const toCheck = new Set<string>();
  let checkTimer: number | undefined;

  function checkPathsSoon() {
    clearTimeout(checkTimer);
    checkTimer = window.setTimeout(checkPaths, 0);
  }

  async function checkPaths() {
    const paths = [...toCheck];
    toCheck.clear();
    if (!paths.length) return;
    const kinds = await invoke<FileLinkInfo['kind'][]>('vault_path_kinds', { paths }).catch(() => null);
    let changed = false;
    paths.forEach((path, i) => {
      const kind = kinds?.[i] ?? null;
      if (pathKinds.get(path) !== kind) changed = true;
      pathKinds.set(path, kind);
    });
    if (changed) view?.dispatch({ effects: linksChanged.of(null) });
  }

  function recheckPaths() {
    for (const path of pathKinds.keys()) toCheck.add(path);
    checkPathsSoon();
  }

  function fileLinkInfo(path: string): FileLinkInfo {
    if (!pathKinds.has(path) && !toCheck.has(path)) {
      toCheck.add(path);
      checkPathsSoon();
    }
    const kind = pathKinds.get(path) ?? null;
    const icon = kind
      ? fileIcon({ name: pathName(path), isDir: kind === 'dir' }, get(settings).fileIconTheme, get(isLightTheme))
      : null;
    return { kind, icon };
  }

  /** Puts a link to a path at the cursor. Selected text becomes what the link shows. */
  export function insertFileLink(path: string) {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    const link = fileLinkMarkdown(path, selected && !selected.includes('\n') ? selected : undefined);
    view.dispatch({
      changes: { from, to, insert: link },
      selection: { anchor: from + link.length },
      userEvent: 'input',
    });
    view.focus();
  }

  export function focus() {
    view?.focus();
  }

  /** Colors the selection, or the colored text the cursor is in. Null takes the color off. */
  export function setColor(color: string | null) {
    if (!view) return;
    const change = colorChange(view.state, color);
    if (change) view.dispatch(change);
    view.focus();
  }

  // ── Pictures ─────────────────────────────────────────────────────────────

  function imageSrc(address: string, embed: boolean): string | null {
    if (/^(https?:|data:image\/)/i.test(address)) return address;
    const root = get(vaultRoot);
    if (!root) return null;
    const inVault = (relative: string) => convertFileSrc(`${root}\\${relative.replaceAll('/', '\\')}`);
    if (embed) {
      const found = resolveImage(address, get(vaultImages));
      return found ? inVault(found) : null;
    }
    const clean = address.replace(/^<(.*)>$/, '$1');
    const outside = filePathFromUrl(clean);
    if (outside) return convertFileSrc(outside);
    // Otherwise it's relative to the note, the way Markdown means it.
    return inVault(besideNote(clean));
  }

  /** Where an address written relative to this note is, inside the vault. */
  function besideNote(address: string): string {
    let decoded = address;
    try {
      decoded = decodeURIComponent(address);
    } catch {
      // A stray % in what was typed: use it as written.
    }
    const parts: string[] = shown ? parentOf(shown).split('/').filter(Boolean) : [];
    for (const part of decoded.replaceAll('\\', '/').split('/')) {
      if (part === '..') parts.pop();
      else if (part && part !== '.') parts.push(part);
    }
    return parts.join('/');
  }

  /**
   * A picture's text as it can go in any note. ![[...]] finds the picture from anywhere, but
   * ![](...) is relative to the note it's in, so that becomes ![[...]] when it moves.
   */
  function portablePicture(source: string): string {
    const match = source.match(/^!\[([^\]]*)\]\((.*)\)$/s);
    if (!match) return source;
    const address = match[2].trim().replace(/^<(.*)>$/, '$1');
    if (/^(https?:|data:image\/)/i.test(address) || filePathFromUrl(address)) return source;
    const width = match[1].match(/\|\s*(\d+)\s*$/)?.[1];
    return `![[${besideNote(address)}${width ? `|${width}` : ''}]]`;
  }

  /** Takes a picture out of the note, and its line too if nothing else is on it. */
  function removePicture(note: string, from: number, source: string): boolean {
    if (!view || shown !== note) return false;
    const doc = view.state.doc;
    let at = doc.sliceString(from, from + source.length) === source ? from : -1;
    if (at < 0) {
      // Typed around since: the copy nearest where it was.
      const text = doc.toString();
      const before = text.lastIndexOf(source, from);
      const after = text.indexOf(source, from);
      at = before < 0 ? after : after < 0 ? before : from - before <= after - from ? before : after;
    }
    if (at < 0) return false;
    const line = doc.lineAt(at);
    const alone = (line.text.slice(0, at - line.from) + line.text.slice(at - line.from + source.length)).trim() === '';
    let range = { from: at, to: at + source.length };
    if (alone) {
      range = line.to < doc.length ? { from: line.from, to: line.to + 1 } : { from: Math.max(0, line.from - 1), to: line.to };
    }
    view.dispatch({ changes: range, userEvent: 'delete' });
    return true;
  }

  function movePicture(from: number, source: string) {
    const note = shown;
    if (!note) return;
    pictureToMove.set({ note, text: portablePicture(source), remove: () => removePicture(note, from, source) });
  }

  const imagesIn = (data: DataTransfer | null) => [...(data?.files ?? [])].filter((file) => file.type.startsWith('image/'));

  function asBase64(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(file);
    });
  }

  function attachmentName(file: File): string {
    // A picture pasted from the clipboard has no real name of its own.
    if (!file.name || /^image\.[a-z]+$/i.test(file.name)) {
      const stamp = new Date().toISOString().replace(/[-:]/g, '').replace('T', '-').slice(0, 15);
      const extension = file.type.split('/')[1]?.replace('jpeg', 'jpg').replace('+xml', '') || 'png';
      return `Pasted image ${stamp}.${extension}`;
    }
    return file.name.replace(/[\\/:*?"<>|[\]#^]/g, '-').replace(/^[. ]+/, '');
  }

  /**
   * Pictures don't sync, so one added to a shared note would only show here. Says so,
   * and suggests a link instead. Gives back whether to add it anyway.
   */
  async function pictureStaysHere(): Promise<boolean> {
    const folder = shown ? syncedFolderOf(shown) : undefined;
    if (!folder?.shared) return true;
    const project = get(projects).find((p) => p.id === folder.project_id)?.name ?? 'this project';
    return confirmAction(
      `Pictures don't sync, so the others in ${project} won't see this one. To share it, put it somewhere you all can open, like a shared drive or a picture host, and paste its link here: a link to a picture shows as the picture.`,
      { title: 'This picture stays on your computer', confirm: 'Keep it just for me', cancel: 'Cancel', safe: true },
    );
  }

  /** Saves pictures into the vault and adds them to the note where the cursor is. */
  async function addImages(files: File[]) {
    if (!(await pictureStaysHere())) return;
    try {
      const added: string[] = [];
      for (const file of files) {
        const relative = await saveAttachment(attachmentName(file), await asBase64(file));
        const name = relative.slice(relative.lastIndexOf('/') + 1);
        // The short name is enough unless another picture in the vault has it too.
        added.push(resolveImage(name, get(vaultImages)) === relative ? `![[${name}]]` : `![[${relative}]]`);
      }
      if (!view) return;
      const { from, to } = view.state.selection.main;
      const insert = added.join('\n');
      view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: 'input' });
    } catch (e) {
      onstatus('failed', `the picture wasn't saved: ${e}`);
    }
  }

  /**
   * A link to a picture, as pasted: an address ending in a picture's extension, or on
   * i.imgur.com. Shared notes take pictures as links, since pictures don't sync.
   */
  function pictureLink(text: string): string | null {
    const url = text.trim();
    if (!/^https?:\/\/\S+$/i.test(url)) return null;
    let address: URL;
    try {
      address = new URL(url);
    } catch {
      return null;
    }
    const picture = /\.(png|jpe?g|gif|webp|svg|bmp|avif)$/i.test(address.pathname) || address.hostname === 'i.imgur.com';
    return picture ? url : null;
  }

  /** Pastes a picture's link as the picture, unless it's going inside a link being written. */
  function pastePictureLink(editor: EditorView, text: string): boolean {
    const url = pictureLink(text);
    if (!url) return false;
    const { from, to } = editor.state.selection.main;
    const before = editor.state.sliceDoc(Math.max(0, from - 1), from);
    if (before === '(' || before === '<' || before === '[') return false;
    const insert = `![](${/[()\s]/.test(url) ? `<${url}>` : url})`;
    editor.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: 'input.paste' });
    return true;
  }

  const pictureEvents = EditorView.domEventHandlers({
    paste(event, editor) {
      const files = imagesIn(event.clipboardData);
      if (!files.length) {
        const text = event.clipboardData?.getData('text/plain') ?? '';
        if (pastePictureLink(editor, text)) {
          event.preventDefault();
          return true;
        }
        return false;
      }
      event.preventDefault();
      addImages(files);
      return true;
    },
    drop(event, editor) {
      const files = imagesIn(event.dataTransfer);
      if (!files.length) return false;
      event.preventDefault();
      const position = editor.posAtCoords({ x: event.clientX, y: event.clientY });
      if (position !== null) editor.dispatch({ selection: { anchor: position } });
      addImages(files);
      return true;
    },
  });

  // ── Suggestions ──────────────────────────────────────────────────────────

  const previewOptions: LivePreviewOptions = {
    linkStatus: (target) => resolveLink(target, shown ?? '', allPaths()).status,
    fileLink: fileLinkInfo,
    openLink: (target, toTheSide) => openLink(target, toTheSide),
    openUrl: (url) => openUrl(url),
    openTag: (tag) => openTag(tag),
    imageSrc,
    stickyExists,
    stickyHolding,
    putOnSticky: (code, language) => sendToSticky(code, language),
    showSticky: (id) => {
      showStickyNote(id).catch((e) => onerror(String(e)));
    },
    run: (code, language) => {
      runVaultCode(code, language).catch((e) => onerror(`The code couldn't be run: ${e}`));
    },
    runsRightAway: () => get(settings).vaultRunPressEnter,
    movePicture,
    viewPicture: (src, name) => pictureToView.set({ src, name }),
    // In a synced note, a picture that isn't here was most likely added on another computer.
    missingPicture: (written) => {
      if (!shown || !syncedFolderOf(shown) || /^<?(https?:|data:)/i.test(written)) return null;
      const name = written.replace(/^<(.*)>$/, '$1').split(/[\\/]/).pop();
      return `${name} isn't on this computer. Pictures don't sync, so only whoever added it sees it. Linking to a picture shows it for everyone.`;
    },
    taskChip,
    openTask: (id) => {
      openTask(id).catch((e) => onerror(e instanceof Error ? e.message : String(e)));
    },
    sendTask: (line, text) => {
      if (shown) sendItemToPlanner(shown, line, text).catch((e) => onerror(e instanceof Error ? e.message : String(e)));
    },
  };

  function sendToSticky(content: string, language: string | null) {
    if (!shown) return;
    putOnStickyNote(content, language, shown).catch((e) => onerror(`The sticky note wasn't made: ${e}`));
  }

  /** The selected text, or the code block the cursor is in. */
  function putSelectionOnSticky() {
    if (!view) return;
    const { from, to, empty } = view.state.selection.main;
    const block = fencedBlockAt(view.state, from);
    if (empty) {
      if (block?.code) sendToSticky(block.code, block.language);
      else onerror('Select some text or put the cursor in a code block first.');
      return;
    }
    const selected = view.state.sliceDoc(from, to);
    // Inside a code block it's still code, so it keeps its language and its run button.
    if (block && fencedBlockAt(view.state, to)) sendToSticky(selected.replace(/\s+$/, ''), block.language);
    else sendToSticky(selected, null);
  }

  $effect(() => {
    if (!focused) return;
    setFocusedEditorAction(putSelectionOnSticky);
    return () => setFocusedEditorAction(null);
  });

  /** Suggests notes after [[ and finishes the link with what will lead to the one picked. */
  function linkSuggestions(context: CompletionContext) {
    const typed = context.matchBefore(/\[\[[^\[\]\n|#]*/);
    if (!typed) return null;
    const here = shown ?? '';
    const paths = allPaths();
    const options: Completion[] = paths
      .filter((path) => path !== here)
      .map((path) => ({
        label: noteName(path),
        detail: parentOf(path),
        // A note in the same node is the one a bare name would lead to, so it comes first.
        boost: parentOf(path) === parentOf(here) ? 1 : 0,
        apply: (target, _completion, from, to) => {
          const link = linkTargetFor(here, path, paths);
          const closed = target.state.sliceDoc(to, to + 2) === ']]';
          const insert = closed ? link : `${link}]]`;
          target.dispatch({
            changes: { from, to, insert },
            selection: { anchor: from + link.length + 2 },
            userEvent: 'input.complete',
          });
        },
      }));
    // Sticky notes come after the notes, and turn the [[ into a link of their own kind.
    for (const sticky of get(stickyNotes)) {
      const title = stickyTitle(sticky.text);
      if (!title) continue;
      options.push({
        label: title,
        detail: 'Sticky note',
        boost: -1,
        apply: (target, _completion, from, to) => {
          const closed = target.state.sliceDoc(to, to + 2) === ']]';
          const insert = `[${title}](${stickyUrl(sticky.id)})`;
          target.dispatch({
            changes: { from: from - 2, to: closed ? to + 2 : to, insert },
            selection: { anchor: from - 2 + insert.length },
            userEvent: 'input.complete',
          });
        },
      });
    }
    return { from: typed.from + 2, options, validFor: /^[^\[\]\n|#]*$/ };
  }

  /** Suggests tags already in use, once something follows the #. */
  function tagSuggestions(context: CompletionContext) {
    const typed = context.matchBefore(/(?<![^\s(])#[\p{L}\p{N}_/-]+/u);
    if (!typed) return null;
    const options: Completion[] = collectTags(get(vaultNotes)).map((use) => ({
      label: use.tag,
      detail: String(use.hits.length),
    }));
    return { from: typed.from + 1, options, validFor: /^[\p{L}\p{N}_/-]*$/u };
  }

  type ColorCompletion = Completion & { swatch?: string };

  /** After color: or --color, offers the colors and takes a hex code. */
  function colorSuggestions(context: CompletionContext) {
    const typed = context.matchBefore(/(?<![\w-])(?:--color[\s:]*|color:\s*)#?[0-9a-z]*$/i);
    if (!typed) return null;
    // Writing about CSS in a code block shouldn't bring this up.
    if (/Code|Fence/.test(syntaxTree(context.state).resolveInner(context.pos, -1).name)) return null;
    const word = /#?[0-9a-z]*$/i.exec(typed.text)?.[0].toLowerCase() ?? '';
    const color = (value: string): ColorCompletion => ({
      label: value,
      swatch: textColorValue(value),
      apply: (target, _completion, from, to) => {
        const insert = `{${value}: }`;
        target.dispatch({
          changes: { from, to, insert },
          selection: { anchor: from + insert.length - 1 },
          userEvent: 'input.complete',
        });
      },
    });
    const options: ColorCompletion[] = [];
    if (word.startsWith('#')) {
      if (isHexColor(word)) options.push(color(word));
      else options.push({ label: word, detail: 'keep typing a hex code, like #ff8800', apply: () => {} });
    } else {
      for (const name of Object.keys(textColors())) if (name.startsWith(word)) options.push(color(name));
      if (!word) {
        options.push({
          label: '#',
          detail: 'type a hex code',
          apply: (target, _completion, _from, to) => {
            target.dispatch({ changes: { from: to, insert: '#' }, selection: { anchor: to + 1 } });
            startCompletion(target);
          },
        });
      }
    }
    if (!options.length) return null;
    return { from: typed.from, options, filter: false };
  }

  // A typed } steps over the one a color already has, so typing it doesn't leave two.
  const stepOverBrace = EditorView.inputHandler.of((editor, from, to, text) => {
    if (text !== '}' || from !== to || editor.state.sliceDoc(from, from + 1) !== '}') return false;
    editor.dispatch({ selection: { anchor: from + 1 } });
    return true;
  });

  const codeColors = HighlightStyle.define([
    { tag: tags.keyword, color: '#569cd6' },
    { tag: [tags.string, tags.special(tags.string)], color: '#ce9178' },
    { tag: tags.comment, color: '#7f8a93', fontStyle: 'italic' },
    { tag: [tags.number, tags.bool, tags.null], color: '#4fa873' },
    { tag: [tags.function(tags.variableName), tags.function(tags.propertyName)], color: '#c8a85f' },
    { tag: [tags.typeName, tags.className], color: '#3fb5a3' },
  ]);

  const theme = EditorView.theme({
    '&': { height: '100%', background: 'transparent', color: 'var(--text-main)', fontSize: '15px' },
    '&.cm-focused': { outline: 'none' },
    '.cm-scroller': { fontFamily: 'var(--font-global)', lineHeight: '1.6', overflow: 'auto' },
    '.cm-content': { maxWidth: '760px', margin: '0 auto', padding: '8px 24px 40vh', caretColor: 'var(--text-main)' },
    '.cm-cursor': { borderLeftColor: 'var(--text-main)' },
    '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, .cm-content ::selection': { background: 'var(--selection)' },
    '.cm-placeholder': { color: 'var(--text-muted)' },
    '.cm-h1': { fontSize: '1.9em', fontWeight: '700', lineHeight: '1.3', paddingTop: '0.4em' },
    '.cm-h2': { fontSize: '1.5em', fontWeight: '700', lineHeight: '1.3', paddingTop: '0.4em' },
    '.cm-h3': { fontSize: '1.25em', fontWeight: '600', paddingTop: '0.3em' },
    '.cm-h4, .cm-h5, .cm-h6': { fontWeight: '600' },
    '.cm-em': { fontStyle: 'italic' },
    '.cm-strong': { fontWeight: '700' },
    '.cm-strike': { textDecoration: 'line-through' },
    '.cm-inline-code': {
      fontFamily: "'Fira Code', monospace",
      fontSize: '0.88em',
      background: 'var(--bg-input)',
      borderRadius: '3px',
      padding: '1px 3px',
    },
    '.cm-code-line': { fontFamily: "'Fira Code', monospace", fontSize: '0.88em', background: 'var(--bg-input)', paddingLeft: '12px' },
    '.cm-code-fence': { fontSize: '0.4em', lineHeight: '1' },
    '.cm-code-head': { position: 'relative', minHeight: '28px' },
    // Across the whole line, but only the buttons take clicks: the rest opens the block to edit.
    '.cm-code-tools': {
      position: 'absolute', top: '3px', right: '6px', left: '12px',
      display: 'flex', alignItems: 'center', gap: '4px',
      fontFamily: 'var(--font-global)', pointerEvents: 'none',
    },
    '.cm-code-language': { flex: '1', color: 'var(--text-muted)', fontSize: '12px' },
    '.cm-code-tool': {
      padding: '1px 7px', border: '1px solid var(--border)', borderRadius: '4px',
      background: 'var(--bg-panel)', color: 'var(--text-muted)',
      fontFamily: 'inherit', fontSize: '11px', lineHeight: '1.5', cursor: 'pointer', pointerEvents: 'auto',
    },
    '.cm-code-tool:hover': { borderColor: 'var(--border-focus)', color: 'var(--text-main)' },
    '.cm-quote': { borderLeft: '3px solid var(--border-focus)', paddingLeft: '12px', color: 'var(--text-muted)' },
    '.cm-bullet': { color: 'var(--text-muted)' },
    '.cm-rule': { display: 'inline-block', width: '100%', height: '1px', background: 'var(--text-muted)', verticalAlign: 'middle' },
    '.cm-md-link, .cm-wikilink, .cm-tag': { cursor: 'pointer' },
    '.cm-md-link': { color: 'var(--border-focus)', textDecoration: 'underline' },
    '.cm-file-link-missing': { color: 'var(--text-muted)', textDecoration: 'underline dashed' },
    '.cm-file-link-icon': { cursor: 'pointer', marginRight: '3px' },
    '.cm-file-link-icon svg': { display: 'inline-block', verticalAlign: '-2px' },
    '.cm-wikilink-ok': { color: 'var(--border-focus)' },
    '.cm-wikilink-missing': { color: 'var(--text-muted)', textDecoration: 'underline dashed' },
    '.cm-wikilink-ambiguous': { color: '#d97706', textDecoration: 'underline dotted' },
    '.cm-tag': {
      color: 'var(--border-focus)',
      background: 'color-mix(in srgb, var(--border-focus) 14%, transparent)',
      borderRadius: '10px',
      padding: '1px 6px',
      fontSize: '0.9em',
    },
    '.cm-task-box': { margin: '0 6px 0 0', verticalAlign: '-1px', cursor: 'pointer', accentColor: 'var(--border-focus)' },
    '.cm-task-done': { color: 'var(--text-muted)', textDecoration: 'line-through' },
    // Inline blocks, so that the line through a finished item stops before them.
    '.cm-task-chip': {
      display: 'inline-block', padding: '0 7px', border: 'none', borderRadius: '9px', verticalAlign: '1px',
      background: 'color-mix(in srgb, var(--border-focus) 14%, transparent)', color: 'var(--border-focus)',
      font: '11px/18px var(--font-global)', cursor: 'pointer',
    },
    '.cm-task-chip:hover': { background: 'color-mix(in srgb, var(--border-focus) 26%, transparent)' },
    '.cm-task-chip-late': { background: 'rgba(239, 68, 68, 0.14)', color: '#f87171' },
    '.cm-task-chip-late:hover': { background: 'rgba(239, 68, 68, 0.26)' },
    '.cm-task-chip-missing, .cm-task-chip-missing:hover': { background: 'var(--bg-input)', color: 'var(--text-muted)' },
    '.cm-task-line': { position: 'relative' },
    '.cm-task-send': {
      position: 'absolute', top: '1px', right: '0', padding: '1px 8px', opacity: '0', pointerEvents: 'none',
      border: '1px solid var(--border)', borderRadius: '4px', background: 'var(--bg-panel)', color: 'var(--text-muted)',
      font: '11px/18px var(--font-global)', cursor: 'pointer',
    },
    '.cm-task-line:hover .cm-task-send, .cm-task-send:focus-visible': { opacity: '1', pointerEvents: 'auto' },
    '.cm-task-send:hover': { borderColor: 'var(--border-focus)', color: 'var(--text-main)' },
    // Keeps a picture from adding an empty line above and below it.
    '.cm-image': { display: 'inline-block', verticalAlign: 'bottom', maxWidth: '100%', position: 'relative' },
    '.cm-image-tools': {
      position: 'absolute', top: '12px', right: '6px', display: 'flex', gap: '6px', opacity: '0', transition: 'opacity .12s',
    },
    '.cm-image-tools button': {
      whiteSpace: 'nowrap', padding: '3px 9px', borderRadius: '5px', border: '1px solid var(--border)', cursor: 'pointer',
      background: 'var(--bg-panel)', color: 'var(--text-main)', font: '12px var(--font-global)',
    },
    '.cm-image:hover .cm-image-tools, .cm-image-tools:focus-within': { opacity: '1' },
    '.cm-image-tools button:hover': { borderColor: 'var(--border-focus)' },
    '.cm-image img': { display: 'block', maxWidth: '100%', maxHeight: '70vh', margin: '6px 0', borderRadius: '4px', cursor: 'zoom-in' },
    '.cm-image-missing': { color: 'var(--text-muted)', fontStyle: 'italic', fontSize: '0.9em' },
    '.cm-table-holder': { padding: '8px 6px', overflowX: 'auto' },
    '.cm-table': { borderCollapse: 'collapse', cursor: 'text', fontSize: '0.95em' },
    '.cm-table th, .cm-table td': { border: '1px solid var(--border)', padding: '4px 10px', overflowWrap: 'anywhere' },
    '.cm-table th': { background: 'var(--bg-input)', fontWeight: '600', textAlign: 'left' },
    '.cm-color-mark': { color: 'var(--text-muted)' },
    '.cm-color-hint': { marginLeft: '10px', color: 'var(--text-muted)', fontSize: '12px', fontWeight: '400', opacity: '0.75', pointerEvents: 'none', userSelect: 'none' },
    '.cm-color-swatch': { display: 'inline-block', width: '10px', height: '10px', borderRadius: '50%', marginRight: '7px' },
    '.cm-tooltip': { background: 'var(--bg-panel)', border: '1px solid var(--border)', fontFamily: 'var(--font-global)' },
    '.cm-tooltip-autocomplete ul li[aria-selected]': { background: 'var(--selection)', color: 'var(--text-main)' },
    '.cm-completionDetail': { color: 'var(--text-muted)', fontStyle: 'normal', marginLeft: '8px' },
  });

  function stateFor(text: string) {
    return EditorState.create({
      doc: text,
      extensions: [
        history(),
        EditorView.lineWrapping,
        keymap.of([indentWithTab, ...defaultKeymap, ...historyKeymap]),
        markdown({ base: markdownLanguage, codeLanguages: languages }),
        syntaxHighlighting(codeColors),
        autocompletion({
          override: [colorSuggestions, linkSuggestions, tagSuggestions],
          icons: false,
          addToOptions: [
            {
              position: 20,
              render(completion: ColorCompletion) {
                if (!completion.swatch) return null;
                const swatch = document.createElement('span');
                swatch.className = 'cm-color-swatch';
                swatch.style.background = completion.swatch;
                return swatch;
              },
            },
          ],
        }),
        // Tab picks from an open list, as Enter does, and otherwise leaves colored text.
        Prec.highest(keymap.of([{ key: 'Tab', run: acceptCompletion }])),
        leaveColor,
        stepOverBrace,
        livePreview(previewOptions),
        pictureEvents,
        placeholder('Start writing...'),
        theme,
        EditorView.updateListener.of((update) => {
          if (update.docChanged && !update.transactions.every((tr) => tr.annotation(fromFile))) scheduleSave(update.state.doc.toString());
        }),
      ],
    });
  }

  function scheduleSave(text: string) {
    if (!shown) return;
    waiting = { path: shown, text };
    onstatus('unsaved');
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(flush, SAVE_DELAY_MS);
  }

  let saving: Promise<void> = Promise.resolve();

  /** Saves what's waiting, and settles once that and any save before it are done. */
  function flush(): Promise<void> {
    clearTimeout(saveTimer);
    if (waiting) {
      const { path, text } = waiting;
      waiting = null;
      onstatus('saving');
      saving = saving.then(() => save(path, text));
    }
    return saving;
  }

  /** The file's text that what's in the editor started from: saves merge with changes made since. */
  let base: string | null = null;

  async function save(path: string, text: string) {
    try {
      const written = await saveNote(path, text, path === shown ? base : noteText(path));
      if (path === shown) base = written;
      if (!waiting) onstatus('saved');
    } catch (e) {
      // Kept, so that the next change or switch to another note tries again.
      waiting = waiting ?? { path, text };
      onstatus('failed', String(e));
    }
  }

  function goToLine(line: number) {
    if (!view) return;
    const target = view.state.doc.line(Math.min(line, view.state.doc.lines));
    view.dispatch({
      selection: { anchor: target.from },
      effects: EditorView.scrollIntoView(target.from, { y: 'center' }),
    });
    view.focus();
  }

  function takePendingLine() {
    const pending = get(pendingLine);
    if (pending && pending.path === shown) {
      pendingLine.set(null);
      goToLine(pending.line);
    }
  }

  const sameText = (state: EditorState, text: string) => state.doc.toString() === text.replace(/\r\n?/g, '\n');

  function showNote(next: string | null) {
    if (!view || next === shown) return;
    if (shown) saved.set(shown, { state: view.state, scroll: view.scrollDOM.scrollTop });
    flush();
    const text = next ? noteText(next) : null;
    if (!next || text === null) {
      // Nothing to edit, so nothing typed here can end up in the note that was showing.
      shown = null;
      view.setState(stateFor(''));
      syncFocus(view);
      return;
    }
    shown = next;
    base = text;
    const kept = saved.get(next);
    if (kept && sameText(kept.state, text)) {
      view.setState(kept.state);
      view.scrollDOM.scrollTop = kept.scroll;
    } else {
      // The editor keeps single line breaks however the file writes them.
      view.setState(stateFor(text));
    }
    syncFocus(view);
    recheckPaths();
    onstatus('saved');
    if (focused) view.focus();
    takePendingLine();
  }

  /** Puts new text in by changing only what's different, so the cursor and scrolling stay put. */
  function changeText(next: string, undoable: boolean, saved: boolean) {
    if (!view) return;
    const old = view.state.doc.toString();
    if (next === old) return;
    let from = 0;
    while (from < old.length && from < next.length && old[from] === next[from]) from += 1;
    let end = 0;
    while (end < old.length - from && end < next.length - from && old[old.length - 1 - end] === next[next.length - 1 - end]) end += 1;
    const { main } = view.state.selection;
    view.dispatch({
      changes: { from, to: old.length - end, insert: next.slice(from, next.length - end) },
      // At the end of the note, it stays at the end, rather than in front of what's added.
      selection: main.empty && main.head === old.length ? { anchor: next.length } : undefined,
      annotations: [Transaction.addToHistory.of(undoable), fromFile.of(saved)],
    });
  }

  function editShown(note: string, change: (text: string) => string, undoable: boolean): boolean {
    if (!view || shown !== note) return false;
    changeText(change(view.state.doc.toString()), undoable, false);
    return true;
  }

  /** The note's text may have been changed from outside, such as by moving another note. */
  function catchUp() {
    // While typing waits to be saved, the save merges in what changed instead.
    if (!view || !shown || waiting) return;
    const text = noteText(shown);
    if (text !== null && !sameText(view.state, text)) {
      changeText(text.replace(/\r\n?/g, '\n'), false, true);
      onstatus('saved');
    }
    base = text;
  }

  $effect(() => {
    const next = path;
    untrack(() => showNote(next));
  });

  // A closed tab's undo history goes with it.
  $effect(() => {
    const open = new Set(openPaths);
    for (const key of [...saved.keys()]) if (!open.has(key)) saved.delete(key);
  });

  const runsRightAway = derived(settings, ($settings) => $settings.vaultRunPressEnter);

  let unsubscribers: (() => void)[] = [];
  let removeFlush: () => void = () => {};
  let removeEdit: () => void = () => {};

  onMount(() => {
    view = new EditorView({ state: stateFor(''), parent: host });
    removeFlush = addEditorFlush(flush);
    removeEdit = addEditorEdit(editShown);
    // Skips the first call, which just reports the current value.
    let started = false;
    const refreshLinks = () => {
      if (started) view?.dispatch({ effects: linksChanged.of(null) });
    };
    unsubscribers = [
      openNoteVersion.subscribe(() => {
        if (started) catchUp();
      }),
      vaultNotes.subscribe(refreshLinks),
      vaultImages.subscribe(refreshLinks),
      vaultColors.subscribe(refreshLinks),
      stickyWords.subscribe(refreshLinks),
      tasks.subscribe(refreshLinks),
      today.subscribe(refreshLinks),
      runsRightAway.subscribe(refreshLinks),
      pendingLine.subscribe(() => {
        if (started) takePendingLine();
      }),
    ];
    started = true;
    showNote(path);
    window.addEventListener('focus', recheckPaths);
  });

  onDestroy(() => {
    flush();
    clearTimeout(checkTimer);
    window.removeEventListener('focus', recheckPaths);
    removeFlush();
    removeEdit();
    unsubscribers.forEach((stop) => stop());
    view?.destroy();
    view = undefined;
  });
</script>

<div class="note-editor" bind:this={host}></div>

<style>
  .note-editor { height: 100%; min-height: 0; }
  .note-editor :global(.cm-editor) { height: 100%; }
</style>
