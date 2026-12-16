// Render-as-you-type for Markdown. The text in the editor is always the file's exact
// text. This only hides the Markdown symbols and styles what's left, on every line but
// the ones the cursor is on, so that the symbols are there to edit when they're needed.

import { syntaxTree } from '@codemirror/language';
import { StateEffect, StateField, type EditorState, type Extension, type Range } from '@codemirror/state';
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view';
import type { SyntaxNode } from '@lezer/common';
import { findColors, findLinks, findTags, isImageName, stripColors, textColorValue } from '$lib/utils/vaultLinks';
import { filePathFromUrl } from '$lib/utils/fileLinks';
import { taskIdFromUrl, unlinkedItemWords } from '$lib/utils/taskLinks';
import type { TaskChip } from '$lib/stores/vaultTaskLinks';
import { isCommandLanguage, isScriptLanguage } from '$lib/utils/terminalInput';
import type { FileIconData } from '$lib/utils/fileIcons';

export type LinkStatus = 'ok' | 'missing' | 'ambiguous';

/** What's known about a link to a file or folder. A kind of null means it's still being checked. */
export type FileLinkInfo = { kind: 'file' | 'dir' | 'missing' | null; icon: FileIconData | null };

export type LivePreviewOptions = {
  linkStatus: (target: string) => LinkStatus;
  fileLink: (path: string) => FileLinkInfo;
  openLink: (target: string, toTheSide: boolean) => void;
  openUrl: (url: string) => void;
  openTag: (tag: string) => void;
  /** Where to load a picture from, or null if it can't be found. */
  imageSrc: (address: string, embed: boolean) => string | null;
  /** Whether a link to a sticky note, by its id, still has a note to go to. */
  stickyExists: (id: string) => boolean;
  /** The sticky note already holding this code, if any. */
  stickyHolding: (code: string) => string | null;
  putOnSticky: (code: string, language: string) => void;
  showSticky: (id: string) => void;
  run: (code: string, language: string) => void;
  /** Whether the Run button starts a command, or leaves it waiting for Enter. */
  runsRightAway: () => boolean;
  /** Moves a picture to another note: where its text starts, and the text itself. */
  movePicture?: (from: number, source: string) => void;
  /** Shows a picture larger, to zoom in on. */
  viewPicture: (src: string, name: string) => void;
  /** What to say about a picture that can't be shown, instead of "Picture not found", if anything. */
  missingPicture?: (written: string) => string | null;
  /** What to show after a checklist item that's a task in the Planner. */
  taskChip: (id: string) => TaskChip;
  openTask: (id: string) => void;
  /** Makes a Planner task from a checklist item, given its line and what's on it. */
  sendTask: (line: number, text: string) => void;
};

export type FencedBlock = { code: string; language: string };

/** The code and language of a fenced block, however far it's indented or quoted. */
export function readFencedBlock(state: EditorState, from: number, to: number): FencedBlock {
  const first = state.doc.lineAt(from);
  const last = state.doc.lineAt(to);
  const opening = first.text.match(/^([\s>]*)(`{3,}|~{3,})\s*([^\s`]*)/);
  const prefix = opening?.[1] ?? '';
  const closed = last.number > first.number && /^[\s>]*(`{3,}|~{3,})\s*$/.test(last.text);
  const lines: string[] = [];
  for (let n = first.number + 1; n <= (closed ? last.number - 1 : last.number); n++) {
    const text = state.doc.line(n).text;
    lines.push(text.startsWith(prefix) ? text.slice(prefix.length) : text);
  }
  return { code: lines.join('\n').replace(/\s+$/, ''), language: (opening?.[3] ?? '').toLowerCase() };
}

/** The fenced block around a position, if there is one. */
export function fencedBlockAt(state: EditorState, position: number): FencedBlock | null {
  for (let n: SyntaxNode | null = syntaxTree(state).resolveInner(position, 1); n; n = n.parent) {
    if (n.name === 'FencedCode') return readFencedBlock(state, n.from, n.to);
  }
  return null;
}

/** Tells the editor that notes have come or gone, so its links may have changed. */
export const linksChanged = StateEffect.define<null>();

const hide = Decoration.replace({});

class BulletWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const bullet = document.createElement('span');
    bullet.className = 'cm-bullet';
    bullet.textContent = '•';
    return bullet;
  }
}

class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const rule = document.createElement('span');
    rule.className = 'cm-rule';
    return rule;
  }
}

class CheckboxWidget extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(other: CheckboxWidget) {
    return other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.className = 'cm-task-box';
    box.checked = this.checked;
    box.setAttribute('aria-label', 'Done');
    box.addEventListener('mousedown', (event) => {
      event.preventDefault();
      const marker = view.posAtDOM(box);
      view.dispatch({
        changes: { from: marker + 1, to: marker + 2, insert: this.checked ? ' ' : 'x' },
        userEvent: 'input',
      });
    });
    // The text decides whether it's ticked, and the box is redrawn from that.
    box.addEventListener('click', (event) => event.preventDefault());
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

/** Stands in for the link to a task in the Planner, and says when it's due. */
class TaskChipWidget extends WidgetType {
  constructor(
    readonly id: string,
    readonly chip: TaskChip,
    readonly options: LivePreviewOptions,
  ) {
    super();
  }
  eq(other: TaskChipWidget) {
    return other.id === this.id && other.chip.label === this.chip.label && other.chip.title === this.chip.title && other.chip.look === this.chip.look;
  }
  toDOM() {
    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = `cm-task-chip cm-task-chip-${this.chip.look}`;
    chip.textContent = this.chip.label;
    chip.title = this.chip.title;
    chip.addEventListener('mousedown', (event) => event.preventDefault());
    chip.addEventListener('click', () => this.options.openTask(this.id));
    return chip;
  }
  ignoreEvent() {
    return true;
  }
}

/** Shows at the end of a checklist item while it's pointed at. */
class SendTaskWidget extends WidgetType {
  constructor(readonly options: LivePreviewOptions) {
    super();
  }
  eq() {
    return true;
  }
  toDOM(view: EditorView) {
    const send = document.createElement('button');
    send.type = 'button';
    send.className = 'cm-task-send';
    send.textContent = 'Add to Planner';
    send.title = 'Make this a task in the Planner too. Ticking one ticks the other';
    send.addEventListener('mousedown', (event) => event.preventDefault());
    send.addEventListener('click', () => {
      const line = view.state.doc.lineAt(view.posAtDOM(send));
      this.options.sendTask(line.number, line.text);
    });
    return send;
  }
  ignoreEvent() {
    return true;
  }
}

class ImageWidget extends WidgetType {
  constructor(
    readonly src: string | null,
    readonly alt: string,
    readonly width: number | null,
    readonly written: string,
    /** The text the picture stands in for, such as ![[photo.png]]. */
    readonly source: string,
    readonly options: LivePreviewOptions,
  ) {
    super();
  }
  eq(other: ImageWidget) {
    return other.src === this.src && other.width === this.width && other.alt === this.alt && other.source === this.source;
  }
  toDOM(view: EditorView) {
    const holder = document.createElement('span');
    holder.className = 'cm-image';
    const notFound = () => {
      holder.className = 'cm-image-missing';
      holder.textContent = this.options.missingPicture?.(this.written) ?? `Picture not found: ${this.written}`;
      view.requestMeasure();
    };
    if (!this.src) {
      notFound();
      return holder;
    }
    const image = document.createElement('img');
    image.alt = this.alt;
    image.src = this.src;
    if (this.width) image.style.width = `${this.width}px`;
    // It's taller once it has loaded, so the editor has to measure again.
    image.addEventListener('load', () => view.requestMeasure());
    image.addEventListener('error', notFound);
    image.title = 'Click to zoom';
    // Dragged by accident, a picture could be dropped back into the note as a copy.
    image.draggable = false;
    const { src } = this;
    image.addEventListener('click', () => {
      const address = this.written.replace(/^<(.*)>$/, '$1');
      const name = address.startsWith('data:') ? '' : address.split(/[\\/]/).pop();
      this.options.viewPicture(src, name || this.alt || 'Picture');
    });
    holder.append(image);
    // Clicking shouldn't put the cursor on the line, which would turn the picture back into text.
    holder.addEventListener('mousedown', (event) => event.preventDefault());

    const tools = document.createElement('span');
    tools.className = 'cm-image-tools';
    const button = (text: string, title: string, onclick: () => void) => {
      const made = document.createElement('button');
      made.type = 'button';
      made.textContent = text;
      made.title = title;
      made.addEventListener('click', onclick);
      tools.append(made);
    };
    button('Edit', "Show this picture's text, to change or delete it", () => {
      view.dispatch({ selection: { anchor: view.posAtDOM(holder) + this.source.length } });
      view.focus();
    });
    const { movePicture } = this.options;
    if (movePicture) {
      button('Move to note…', 'Move this picture to the end of another note', () => movePicture(view.posAtDOM(holder), this.source));
    }
    holder.append(tools);
    return holder;
  }
  // Clicks are handled above, except on a picture that wasn't found: that goes to its text.
  ignoreEvent(event: Event) {
    return event.target instanceof Element && !!event.target.closest('.cm-image');
  }
}

/** "photo|300" is a picture called photo, shown 300 pixels wide. */
function splitImageSize(text: string): { alt: string; width: number | null } {
  const match = text.match(/^(.*?)\|\s*(\d+)\s*$/s);
  return match ? { alt: match[1], width: Number(match[2]) } : { alt: text, width: null };
}

function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** Formatting within a table cell. Everything is escaped first, so a cell can't add its own HTML. */
function renderCell(text: string, options: LivePreviewOptions): string {
  return text
    .split(/(`[^`]+`)/)
    .map((part, i) => {
      if (i % 2) return `<code class="cm-inline-code">${escapeHtml(part.slice(1, -1))}</code>`;
      return escapeHtml(part)
        .replace(/\[\[([^\]|]+)(?:\|([^\]]*))?\]\]/g, (_all, target: string, shown?: string) => {
          const clean = target.replace(/#.*$/, '').trim();
          const status = clean ? options.linkStatus(clean.replace(/&#(\d+);/g, (_m, n) => String.fromCharCode(Number(n)))) : 'ok';
          return `<span class="cm-wikilink cm-wikilink-${status}" data-target="${clean}">${shown ?? target}</span>`;
        })
        .replace(/\[([^\]]*)\]\(([^)\s]+)\)/g, '<span class="cm-md-link" data-url="$2">$1</span>')
        .replace(/\*\*\*(.+?)\*\*\*/g, '<strong><em>$1</em></strong>')
        .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
        .replace(/(?<![\w*])\*(?!\s)(.+?)\*(?![\w*])/g, '<em>$1</em>')
        .replace(/~~(.+?)~~/g, '<s>$1</s>')
        .replace(/\{(#[0-9a-f]{3,8}|[a-z][a-z0-9-]*):\s?([^{}]+)\}/gi, (all, color: string, words: string) =>
          stripColors(`{${color}: x}`) === 'x' ? `<span style="color: ${textColorValue(color)}">${words}</span>` : all,
        );
    })
    .join('');
}

function tableCells(line: string): string[] {
  const inner = line.trim().replace(/^\|/, '').replace(/(?<!\\)\|$/, '');
  return inner.split(/(?<!\\)\|/).map((cell) => cell.trim().replace(/\\\|/g, '|'));
}

class TableWidget extends WidgetType {
  constructor(
    readonly lines: string[],
    readonly options: LivePreviewOptions,
  ) {
    super();
  }
  eq(other: TableWidget) {
    return other.lines.join('\n') === this.lines.join('\n');
  }
  toDOM() {
    const align = tableCells(this.lines[1] ?? '').map((cell) => {
      const left = cell.startsWith(':');
      const right = cell.endsWith(':');
      return left && right ? 'center' : right ? 'right' : left ? 'left' : '';
    });
    const row = (cells: string[], tag: 'th' | 'td') => {
      const tr = document.createElement('tr');
      // A row follows the header's columns, however many cells it was written with.
      align.forEach((side, i) => {
        const cell = document.createElement(tag);
        if (side) cell.style.textAlign = side;
        cell.innerHTML = renderCell(cells[i] ?? '', this.options);
        tr.append(cell);
      });
      return tr;
    };
    const table = document.createElement('table');
    table.className = 'cm-table';
    const head = document.createElement('thead');
    head.append(row(tableCells(this.lines[0]), 'th'));
    const body = document.createElement('tbody');
    for (const line of this.lines.slice(2)) body.append(row(tableCells(line), 'td'));
    table.append(head, body);
    // The spacing goes on a holder because the editor leaves margins out when it measures a
    // block, and every click below it would then land on the wrong line.
    const holder = document.createElement('div');
    holder.className = 'cm-table-holder';
    holder.append(table);
    return holder;
  }
  // So that clicking a table shows its text, to edit it.
  ignoreEvent() {
    return false;
  }
}

/** The buttons along the top of a code block. */
class CodeToolsWidget extends WidgetType {
  constructor(
    readonly block: FencedBlock,
    readonly showLanguage: boolean,
    readonly sticky: string | null,
    readonly runsRightAway: boolean,
    readonly options: LivePreviewOptions,
  ) {
    super();
  }
  eq(other: CodeToolsWidget) {
    return (
      other.block.code === this.block.code &&
      other.block.language === this.block.language &&
      other.showLanguage === this.showLanguage &&
      other.sticky === this.sticky &&
      other.runsRightAway === this.runsRightAway
    );
  }
  toDOM() {
    const { code, language } = this.block;
    const holder = document.createElement('span');
    holder.className = 'cm-code-tools';

    const name = document.createElement('span');
    name.className = 'cm-code-language';
    name.textContent = this.showLanguage ? language : '';
    holder.append(name);

    const button = (label: string, title: string, act: () => void) => {
      const element = document.createElement('button');
      element.type = 'button';
      element.className = 'cm-code-tool';
      element.textContent = label;
      element.title = title;
      // Clicking one shouldn't move the cursor into the block and open it up.
      element.addEventListener('mousedown', (event) => event.preventDefault());
      element.addEventListener('click', (event) => {
        event.preventDefault();
        act();
      });
      holder.append(element);
    };

    if (this.sticky) {
      const id = this.sticky;
      button('On a sticky note', 'Show the sticky note with this code', () => this.options.showSticky(id));
    } else {
      button('Sticky note', 'Put this code on a sticky note that links back here', () => this.options.putOnSticky(code, language));
    }
    if (isCommandLanguage(language)) {
      if (this.runsRightAway) button('Run', 'Run this in a new terminal tab', () => this.options.run(code, language));
      else {
        const what = isScriptLanguage(language) ? 'the command that runs this' : 'this';
        button('Terminal', `Type ${what} into a new terminal tab, ready for you to press Enter`, () => this.options.run(code, language));
      }
    }
    return holder;
  }
  ignoreEvent() {
    return true;
  }
}

class FileLinkIcon extends WidgetType {
  constructor(
    readonly url: string,
    readonly icon: FileIconData,
  ) {
    super();
  }
  eq(other: FileLinkIcon) {
    return other.url === this.url && other.icon === this.icon;
  }
  toDOM() {
    const holder = document.createElement('span');
    holder.className = 'cm-file-link-icon';
    holder.dataset.url = this.url;
    holder.innerHTML = `<svg width="14" height="14" viewBox="${this.icon.viewBox ?? '0 0 16 16'}" aria-hidden="true">${this.icon.body}</svg>`;
    return holder;
  }
  // So that Ctrl+click on the icon follows the link too.
  ignoreEvent() {
    return false;
  }
}

/** The decorations, and those of them the cursor and Backspace take as a whole. */
function build(view: EditorView, options: LivePreviewOptions): { all: DecorationSet; whole: DecorationSet } {
  const { state } = view;
  const { doc } = state;
  const found: Range<Decoration>[] = [];
  const whole: Range<Decoration>[] = [];

  // With the keyboard elsewhere, every line shows as finished.
  const activeLines = new Set<number>();
  if (view.hasFocus) {
    for (const range of state.selection.ranges) {
      const last = doc.lineAt(range.to).number;
      for (let n = doc.lineAt(range.from).number; n <= last; n++) activeLines.add(n);
    }
  }
  const isActive = (position: number) => activeLines.has(doc.lineAt(position).number);
  const anyLineActive = (from: number, to: number) => {
    const last = doc.lineAt(to).number;
    for (let n = doc.lineAt(from).number; n <= last; n++) if (activeLines.has(n)) return true;
    return false;
  };
  const hideRange = (from: number, to: number) => {
    if (from < to) found.push(hide.range(from, to));
  };
  const mark = (from: number, to: number, className: string, attributes?: Record<string, string>) => {
    if (from < to) found.push(Decoration.mark({ class: className, attributes }).range(from, to));
  };
  const lineClass = (position: number, className: string) => {
    found.push(Decoration.line({ class: className }).range(doc.lineAt(position).from));
  };
  const eachLine = (from: number, to: number, apply: (lineStart: number) => void) => {
    const last = doc.lineAt(to).number;
    for (let n = doc.lineAt(from).number; n <= last; n++) apply(doc.line(n).from);
  };
  const spaceAfter = (position: number) => (doc.sliceString(position, position + 1) === ' ' ? position + 1 : position);

  /** Marks a link's text, in the way that suits where its address leads. */
  const markLink = (from: number, to: number, url: string) => {
    if (url.startsWith('sticky:')) {
      const exists = options.stickyExists(url.slice('sticky:'.length));
      mark(from, to, `cm-md-link cm-sticky-link${exists ? '' : ' cm-file-link-missing'}`, {
        'data-url': url,
        title: exists ? 'Sticky note' : 'This sticky note has been deleted',
      });
      return;
    }
    const path = filePathFromUrl(url);
    if (!path) {
      mark(from, to, 'cm-md-link', { 'data-url': url });
      return;
    }
    const { kind, icon } = options.fileLink(path);
    mark(from, to, `cm-md-link cm-file-link${kind === 'missing' ? ' cm-file-link-missing' : ''}`, {
      'data-url': url,
      title: path,
    });
    if (icon && !isActive(from)) {
      found.push(Decoration.widget({ widget: new FileLinkIcon(url, icon), side: -1 }).range(from));
    }
  };

  const inCode = (position: number) =>
    ['FencedCode', 'CodeBlock', 'InlineCode'].some((name) => {
      for (let n: SyntaxNode | null = syntaxTree(state).resolveInner(position, 1); n; n = n.parent) {
        if (n.name === name) return true;
      }
      return false;
    });

  const renderLink = (node: SyntaxNode) => {
    const marks = node.getChildren('LinkMark');
    const url = node.getChild('URL');
    // Without both brackets, it isn't finished. A reference link has no URL to follow.
    if (marks.length < 2 || !url) return;
    const taskId = taskIdFromUrl(doc.sliceString(url.from, url.to));
    if (taskId) {
      // Even on the cursor's line, as there's nothing in it to edit.
      const chip = Decoration.replace({ widget: new TaskChipWidget(taskId, options.taskChip(taskId), options) }).range(node.from, node.to);
      found.push(chip);
      whole.push(chip);
      return;
    }
    const textFrom = marks[0].to;
    const textTo = marks[1].from;
    markLink(textFrom, textTo, doc.sliceString(url.from, url.to));
    if (!isActive(node.from)) {
      hideRange(marks[0].from, marks[0].to);
      hideRange(marks[1].from, node.to);
    }
  };

  const blocksWithTools = new Set<number>();
  const itemsWithSend = new Set<number>();

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (ref) => {
        const { name, node } = ref;
        const heading = name.match(/^(?:ATX|Setext)Heading([1-6])$/);
        if (heading) {
          eachLine(ref.from, ref.to, (start) => lineClass(start, `cm-h${heading[1]}`));
          return;
        }
        switch (name) {
          case 'HeaderMark':
            // The underline of a heading written on two lines stays as it is.
            if (node.parent?.name.startsWith('ATX') && !isActive(ref.from)) {
              hideRange(ref.from, ref.from === node.parent.from ? spaceAfter(ref.to) : ref.to);
            }
            break;
          case 'Emphasis':
            mark(ref.from, ref.to, 'cm-em');
            break;
          case 'StrongEmphasis':
            mark(ref.from, ref.to, 'cm-strong');
            break;
          case 'Strikethrough':
            mark(ref.from, ref.to, 'cm-strike');
            break;
          case 'InlineCode':
            mark(ref.from, ref.to, 'cm-inline-code');
            break;
          case 'EmphasisMark':
          case 'StrikethroughMark':
            if (!isActive(ref.from)) hideRange(ref.from, ref.to);
            break;
          case 'CodeMark':
            if (node.parent?.name === 'InlineCode' && !isActive(ref.from)) hideRange(ref.from, ref.to);
            break;
          case 'Link':
            renderLink(node);
            break;
          case 'Image': {
            const marks = node.getChildren('LinkMark');
            const url = node.getChild('URL');
            if (marks.length < 2 || !url || isActive(ref.from)) return false;
            const address = doc.sliceString(url.from, url.to);
            const { alt, width } = splitImageSize(doc.sliceString(marks[0].to, marks[1].from));
            const source = doc.sliceString(ref.from, ref.to);
            const widget = new ImageWidget(options.imageSrc(address, false), alt, width, address, source, options);
            found.push(Decoration.replace({ widget }).range(ref.from, ref.to));
            return false;
          }
          case 'Task': {
            const marker = node.getChild('TaskMarker');
            if (!marker) break;
            const checked = /x/i.test(doc.sliceString(marker.from, marker.to));
            if (checked) mark(marker.to, ref.to, 'cm-task-done');
            const itemLine = doc.lineAt(ref.from);
            if (!itemsWithSend.has(itemLine.from) && unlinkedItemWords(itemLine.text)) {
              itemsWithSend.add(itemLine.from);
              lineClass(itemLine.from, 'cm-task-line');
              found.push(Decoration.widget({ widget: new SendTaskWidget(options), side: 1 }).range(itemLine.to));
            }
            // The brackets show only with the cursor right on them.
            const onMarker = view.hasFocus && state.selection.ranges.some((r) => r.from <= marker.to && r.to >= marker.from);
            if (!onMarker) {
              found.push(Decoration.replace({ widget: new CheckboxWidget(checked) }).range(marker.from, marker.to));
            }
            break;
          }
          case 'Table':
            // Drawn by tableBlocks below.
            return false;
          case 'URL':
            if (node.parent?.name !== 'Link' && node.parent?.name !== 'Image') {
              markLink(ref.from, ref.to, doc.sliceString(ref.from, ref.to));
            }
            break;
          case 'Blockquote':
            eachLine(ref.from, ref.to, (start) => lineClass(start, 'cm-quote'));
            break;
          case 'QuoteMark':
            if (!isActive(ref.from)) hideRange(ref.from, spaceAfter(ref.to));
            break;
          case 'ListMark':
            if (node.nextSibling?.name === 'Task' && /^[-*+]$/.test(doc.sliceString(ref.from, ref.to))) {
              if (!isActive(ref.from)) hideRange(ref.from, spaceAfter(ref.to));
            } else if (!isActive(ref.from) && /^[-*+]$/.test(doc.sliceString(ref.from, ref.to))) {
              found.push(Decoration.replace({ widget: new BulletWidget() }).range(ref.from, ref.to));
            }
            break;
          case 'HorizontalRule':
            if (!isActive(ref.from)) {
              found.push(Decoration.replace({ widget: new RuleWidget() }).range(ref.from, ref.to));
            }
            break;
          case 'FencedCode': {
            eachLine(ref.from, ref.to, (start) => lineClass(start, 'cm-code-line'));
            const firstLine = doc.lineAt(ref.from);
            const open = anyLineActive(ref.from, ref.to);
            const block = readFencedBlock(state, ref.from, ref.to);
            // An empty block has nothing to send anywhere.
            const hasTools = block.code.length > 0;
            if (hasTools && !blocksWithTools.has(firstLine.from)) {
              blocksWithTools.add(firstLine.from);
              lineClass(firstLine.from, 'cm-code-head');
              const widget = new CodeToolsWidget(block, !open, options.stickyHolding(block.code), options.runsRightAway(), options);
              found.push(Decoration.widget({ widget, side: 1 }).range(firstLine.to));
            }
            // The fences show while the cursor is anywhere in the block.
            if (!open) {
              const lastLine = doc.lineAt(ref.to);
              const closed = lastLine.number > firstLine.number && /^\s*(`{3,}|~{3,})\s*$/.test(lastLine.text);
              hideRange(firstLine.from, firstLine.to);
              if (!hasTools) lineClass(firstLine.from, 'cm-code-fence');
              if (closed) {
                hideRange(lastLine.from, lastLine.to);
                lineClass(lastLine.from, 'cm-code-fence');
              }
            }
            return false;
          }
        }
      },
    });

    // [[links]], which Markdown itself doesn't know about. Whole lines are read, since a
    // link could begin above the visible part.
    const start = doc.lineAt(from).from;
    const end = doc.lineAt(to).to;
    for (const link of findLinks(doc.sliceString(start, end))) {
      const linkFrom = start + link.from;
      const linkTo = start + link.to;
      // A fence opening above the visible part isn't in that text, so ask the parser too.
      if (inCode(linkFrom)) continue;

      const target = link.target.trim();

      // ![[picture.png]] shows the picture rather than linking to it.
      if (doc.sliceString(linkFrom - 1, linkFrom) === '!' && isImageName(target)) {
        if (!isActive(linkFrom)) {
          const { width } = splitImageSize(`${link.suffix.replace(/^\|?/, '|')}`);
          const source = doc.sliceString(linkFrom - 1, linkTo);
          const widget = new ImageWidget(options.imageSrc(target, true), target, width, target, source, options);
          found.push(Decoration.replace({ widget }).range(linkFrom - 1, linkTo));
        }
        continue;
      }
      const inner = doc.sliceString(linkFrom + 2, linkTo - 2);
      const pipe = inner.indexOf('|');
      const attributes = { 'data-target': target };
      const className = `cm-wikilink cm-wikilink-${target ? options.linkStatus(target) : 'ok'}`;
      if (isActive(linkFrom)) {
        mark(linkFrom, linkTo, className, attributes);
      } else {
        const shownFrom = pipe < 0 ? linkFrom + 2 : linkFrom + 2 + pipe + 1;
        hideRange(linkFrom, shownFrom);
        mark(shownFrom, linkTo - 2, className, attributes);
        hideRange(linkTo - 2, linkTo);
      }
    }

    for (const tag of findTags(doc.sliceString(start, end))) {
      if (!inCode(start + tag.from)) mark(start + tag.from, start + tag.to, 'cm-tag', { 'data-tag': tag.tag });
    }

    for (const span of findColors(doc.sliceString(start, end))) {
      const spanFrom = start + span.from;
      if (inCode(spanFrom)) continue;
      mark(start + span.textFrom, start + span.textTo, 'cm-colored', { style: `color: ${span.color}` });
      if (isActive(spanFrom)) {
        mark(spanFrom, start + span.textFrom, 'cm-color-mark');
        mark(start + span.textTo, start + span.to, 'cm-color-mark');
      } else {
        hideRange(spanFrom, start + span.textFrom);
        hideRange(start + span.textTo, start + span.to);
      }
    }
  }
  return { all: Decoration.set(found, true), whole: Decoration.set(whole, true) };
}

// ── Tables ───────────────────────────────────────────────────────────────────
// A table replaces whole lines, which CodeMirror only allows from a state field.

const focusChanged = StateEffect.define<boolean>();

const editorHasFocus = StateField.define<boolean>({
  create: () => false,
  update(value, transaction) {
    for (const effect of transaction.effects) if (effect.is(focusChanged)) return effect.value;
    return value;
  },
});

/** A saved state may have been left with the editor in or out of focus, so this catches it up. */
export function syncFocus(view: EditorView) {
  view.dispatch({ effects: focusChanged.of(view.hasFocus) });
}

function buildTables(state: EditorState, options: LivePreviewOptions): DecorationSet {
  const found: Range<Decoration>[] = [];
  const focused = state.field(editorHasFocus);
  for (let node = syntaxTree(state).topNode.firstChild; node; node = node.nextSibling) {
    if (node.name !== 'Table') continue;
    const first = state.doc.lineAt(node.from);
    const last = state.doc.lineAt(node.to);
    const cursorInside = focused && state.selection.ranges.some((r) => r.from <= last.to && r.to >= first.from);
    if (cursorInside) continue;
    const lines: string[] = [];
    for (let n = first.number; n <= last.number; n++) lines.push(state.doc.line(n).text);
    found.push(Decoration.replace({ widget: new TableWidget(lines, options), block: true }).range(first.from, last.to));
  }
  return Decoration.set(found);
}

function tableBlocks(options: LivePreviewOptions): Extension {
  const field = StateField.define<DecorationSet>({
    create: (state) => buildTables(state, options),
    update(value, transaction) {
      const links = transaction.effects.some((effect) => effect.is(linksChanged) || effect.is(focusChanged));
      const parsed = syntaxTree(transaction.state) !== syntaxTree(transaction.startState);
      if (links || parsed || transaction.docChanged || transaction.selection) return buildTables(transaction.state, options);
      return value;
    },
    provide: (self) => EditorView.decorations.from(self),
  });
  return [editorHasFocus, field, EditorView.focusChangeEffect.of((_state, focusing) => focusChanged.of(focusing))];
}

export function livePreview(options: LivePreviewOptions): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      built: { all: DecorationSet; whole: DecorationSet };
      constructor(view: EditorView) {
        this.built = build(view, options);
      }
      update(update: ViewUpdate) {
        const links = update.transactions.some((tr) => tr.effects.some((effect) => effect.is(linksChanged)));
        const parsed = syntaxTree(update.state) !== syntaxTree(update.startState);
        if (links || parsed || update.docChanged || update.viewportChanged || update.selectionSet || update.focusChanged) {
          this.built = build(update.view, options);
        }
      }
    },
    {
      decorations: (plugin) => plugin.built.all,
      provide: (self) => EditorView.atomicRanges.of((view) => view.plugin(self)?.built.whole ?? Decoration.none),
    },
  );

  const clicks = EditorView.domEventHandlers({
    mousedown(event) {
      if (!(event.ctrlKey || event.metaKey) || event.button !== 0) return false;
      const element = event.target as HTMLElement;
      const link = element.closest<HTMLElement>('[data-target]');
      const url = element.closest<HTMLElement>('[data-url]');
      const tag = element.closest<HTMLElement>('[data-tag]');
      if (link?.dataset.target !== undefined) options.openLink(link.dataset.target, event.shiftKey);
      else if (url?.dataset.url) options.openUrl(url.dataset.url);
      else if (tag?.dataset.tag) options.openTag(tag.dataset.tag);
      else return false;
      event.preventDefault();
      return true;
    },
  });

  return [plugin, tableBlocks(options), clicks];
}
