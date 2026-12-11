<script lang="ts">
  import Modal from '../ui/Modal.svelte';

  let { open = false, onclose }: { open?: boolean; onclose: () => void } = $props();

  const HIGHLIGHT = 'vault-help-match';

  let query = $state('');
  let noMatches = $state(false);
  let sections = $state<HTMLElement>();
  let terms = $derived(query.toLowerCase().split(/\s+/).filter(Boolean));

  // Each time the help opens, it starts unfiltered.
  $effect(() => {
    if (!open) query = '';
  });

  $effect(() => {
    if (!sections) return;
    noMatches = !applyFilter(sections, terms);
    highlightMatches(sections, terms);
    sections.scrollTop = 0;
    return () => clearHighlights();
  });

  /**
   * Hides what doesn't match, and returns whether anything does. A table row or note
   * matches when every word is in it or in its section's heading and keywords, so
   * searching for a section's name shows the whole section.
   */
  function applyFilter(root: HTMLElement, words: string[]): boolean {
    let any = false;
    let context = '';
    let heading: HTMLElement | null = null;
    let headingShown = false;

    const closeSection = () => {
      if (heading) heading.hidden = !headingShown;
      any ||= headingShown;
    };
    const matches = (el: Element) => {
      const text = `${context} ${el.textContent}`.toLowerCase();
      return words.every((word) => text.includes(word));
    };
    const show = (el: HTMLElement, visible: boolean) => {
      el.hidden = !visible;
      headingShown ||= visible;
      return visible;
    };

    for (const el of Array.from(root.children) as HTMLElement[]) {
      if (el.tagName === 'H3') {
        closeSection();
        heading = el;
        headingShown = false;
        context = `${el.textContent} ${el.dataset.keywords ?? ''}`;
      } else if (el.tagName === 'TABLE') {
        const rows = Array.from(el.querySelectorAll<HTMLElement>('tbody tr'));
        el.hidden = !rows.map((row) => (row.hidden = !matches(row))).includes(false);
        headingShown ||= !el.hidden;
      } else {
        show(el, matches(el));
      }
    }
    closeSection();
    return any;
  }

  function clearHighlights() {
    if ('highlights' in CSS) CSS.highlights.delete(HIGHLIGHT);
  }

  /** Marks the words on screen without changing the page's content. */
  function highlightMatches(root: HTMLElement, words: string[]) {
    if (!('highlights' in CSS) || words.length === 0) return;
    const ranges: Range[] = [];
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode as Text;
      if (node.parentElement?.closest('[hidden]')) continue;
      const text = node.data.toLowerCase();
      for (const word of words) {
        for (let at = text.indexOf(word); at !== -1; at = text.indexOf(word, at + word.length)) {
          const range = new Range();
          range.setStart(node, at);
          range.setEnd(node, at + word.length);
          ranges.push(range);
        }
      }
    }
    CSS.highlights.set(HIGHLIGHT, new Highlight(...ranges));
  }

  function focusOnOpen(node: HTMLInputElement) {
    node.focus();
  }
</script>

{#snippet example(typed: string)}
  <td class="typed"><code>{typed}</code></td>
{/snippet}

<Modal {open} title="Vault help" width="620px" height="80vh" on:close={onclose}>
  <div class="help">
    <div class="search">
      <input
        type="search"
        placeholder="Search the help"
        aria-label="Search the help"
        spellcheck="false"
        bind:value={query}
        use:focusOnOpen
      />
    </div>
    {#if noMatches}
      <p class="none">Nothing in the help matches “{query.trim()}”.</p>
    {/if}
    <div class="sections" bind:this={sections}>
    <p class="intro">
      Notes are written in Markdown: plain text with a few symbols for formatting. Type the symbols and
      the text changes as you go. They reappear on the line your cursor is on, so you can edit them.
    </p>

    <h3 data-keywords="formatting emphasis strikethrough strikeout inline">Text</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('**bold**')}<td><strong>bold</strong></td></tr>
        <tr>{@render example('*italic*')}<td><em>italic</em></td></tr>
        <tr>{@render example('***bold and italic***')}<td><strong><em>bold and italic</em></strong></td></tr>
        <tr>{@render example('~~crossed out~~')}<td><s>crossed out</s></td></tr>
        <tr>{@render example('`code`')}<td><span class="inline-code">code</span></td></tr>
      </tbody>
    </table>

    <h3 data-keywords="colour highlight hex palette custom">Colored text</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('{red: careful here}')}<td><span style="color: #ef4444">careful here</span></td></tr>
        <tr>{@render example('{#ff8800: my own color}')}<td><span style="color: #ff8800">my own color</span></td></tr>
      </tbody>
    </table>
    <p class="note">
      Type <code>color:</code> or <code>--color</code> to pick from a list, or carry on with a hex code. Type your words,
      then press Tab to get out of the braces and carry on in the normal color, or Enter for a new line. To color words
      you've already written, select them and use the Color button above the note, or Ctrl+Shift+K. The colors with
      names are red, orange, yellow, green, teal, blue, purple, pink and gray. You can add your own names for this vault
      with <strong>Edit this vault's colors</strong> under the Color button, or in Settings, and changing one there
      changes it in every note. Other Markdown apps show this as the text you typed, braces included.
    </p>

    <h3 data-keywords="titles">Headings</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('# Big heading')}<td class="h1">Big heading</td></tr>
        <tr>{@render example('## Medium heading')}<td class="h2">Medium heading</td></tr>
        <tr>{@render example('### Small heading')}<td class="h3">Small heading</td></tr>
      </tbody>
    </table>

    <h3 data-keywords="bullets ordered blockquote horizontal rule line indent">Lists, quotes and dividers</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('- An item')}<td>• An item</td></tr>
        <tr>{@render example('1. A numbered item')}<td>1. A numbered item</td></tr>
        <tr>{@render example('> A quote')}<td><span class="quote">A quote</span></td></tr>
        <tr>{@render example('---')}<td><span class="rule"></span></td></tr>
      </tbody>
    </table>
    <p class="note">
      Enter carries on a list or quote, and Enter on an empty item ends it. Tab indents an item and Shift+Tab undoes that.
    </p>

    <h3 data-keywords="fenced syntax highlighting snippet">Code blocks</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>
          <td class="typed"><code class="block">```js
const a = 1;
```</code></td>
          <td><span class="code-block"><span class="keyword">const</span> a = <span class="number">1</span>;</span></td>
        </tr>
      </tbody>
    </table>
    <p class="note">The word after the first ``` picks the language to color, such as js, python, rust, sql or bash.</p>

    <h3 data-keywords="sticky notes run terminal command bash powershell cmd shell python lua script execute">Sending code to a sticky note or the terminal</h3>
    <p class="note">
      Code blocks have a <strong>Sticky note</strong> button, which puts the code on a new sticky note with a link back to
      this note. The sticky note is a copy, so changing one doesn't change the other. For other text, select it and pick
      <strong>Put selection on a sticky note</strong> from <code>Ctrl+K</code>.
    </p>
    <p class="note">
      Blocks labeled <code>bash</code>, <code>powershell</code>, <code>cmd</code> or <code>shell</code> also have a
      <strong>Terminal</strong> button, which types the code into a new terminal tab, running the shell it's labeled for,
      and waits for you to press Enter. To run it straight away instead, turn on <strong>Run commands right away</strong> in
      Settings, and the button becomes <strong>Run</strong>.
    </p>
    <p class="note">
      <code>python</code> and <code>lua</code> blocks have it too. The code is saved as a temporary script, and the terminal
      shows the command that runs it. It needs Python or Lua installed, and the terminal says so if it isn't.
    </p>

    <h3 data-keywords="wikilink internal sticky notes">Links between notes</h3>
    <table>
      <thead><tr><th>Type this</th><th>To link to</th></tr></thead>
      <tbody>
        <tr>{@render example('[[Setup]]')}<td>The note called Setup</td></tr>
        <tr>{@render example('[[Work/Setup]]')}<td>Setup in the Work node, when there's more than one</td></tr>
        <tr>{@render example('[[Setup|the guide]]')}<td>Setup, but showing the words “the guide”</td></tr>
      </tbody>
    </table>
    <p class="note">
      Typing <code>[[</code> suggests notes. A bare name means the note in the same node, or else the only note
      with that name. <span class="missing">Dashed</span> links lead to a note that doesn't exist yet, and following
      one creates it. <span class="ambiguous">Orange</span> links could mean several notes, and following one asks which.
    </p>
    <p class="note">
      Typing <code>[[</code> suggests sticky notes too, and picking one adds a link to it. Going the other way, typing
      <code>[[</code> on a sticky note suggests notes from here, and clicking the link opens the note.
    </p>

    <h3 data-keywords="url hyperlink web">Links to websites</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('[Example](https://example.com)')}<td><span class="link">Example</span></td></tr>
        <tr>{@render example('https://example.com')}<td><span class="link">https://example.com</span></td></tr>
      </tbody>
    </table>

    <h3 data-keywords="paths open">Links to files and folders</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('[main](C:\\project\\main.rs)')}<td><span class="link">main</span>, which opens the file</td></tr>
        <tr>{@render example('[project](<C:\\my project>)')}<td><span class="link">project</span>, with &lt; &gt; because the path has a space</td></tr>
      </tbody>
    </table>
    <p class="note">
      It's easier to use <strong>Link file</strong> and <strong>Link folder</strong> above the note, which let you pick
      from your computer and work out the address, with any selected text as the link's words. Files open in the Editor
      and folders open in the File Manager. <span class="missing">Dashed</span> links lead to something that isn't there anymore.
    </p>

    <h3 data-keywords="todo to-do checkbox check tick">Task lists</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('- [ ] to do')}<td><input type="checkbox" disabled /> to do</td></tr>
        <tr>{@render example('- [x] done')}<td><input type="checkbox" checked disabled /> <s>done</s></td></tr>
      </tbody>
    </table>
    <p class="note">Click a box to tick it, without having to edit the line.</p>

    <h3 data-keywords="journal diary today calendar planner gantt events tasks due sync">Daily notes</h3>
    <p class="note">
      <strong>Today's note</strong> on the left opens a note for today, and makes it the first time. Daily notes are
      named after their day and kept in a node called Daily. <strong>Day</strong> in the panel on the right shows the
      day's events and tasks from the Planner, and the work on your Gantt charts. Pick a day in its calendar to look at
      another one. Days with a note have a dot, and looking at a day doesn't make a note for it.
    </p>
    <p class="note">
      <strong>Add</strong> beside a task puts it in that day's note. Going the other way, point at a
      <code>- [ ]</code> item in any note and click <strong>Add to Planner</strong>. From a daily note, it's due on that
      day. Either way it's one task in two places, so ticking one ticks the other. Only the tick is shared: changing the
      words in one, or deleting it, leaves the other as it is. The label after the item says when it's due, and opens it
      in the Planner.
    </p>

    <h3 data-keywords="grid columns rows">Tables</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>
          <td class="typed"><code class="block">| Name  | Status |
|-------|--------|
| First | Done   |</code></td>
          <td>A table with a header row and one row below it</td>
        </tr>
      </tbody>
    </table>
    <p class="note">
      This shows as a table until you click into it, when it goes back to text so you can edit it.
      Links and formatting work inside the cells.
    </p>

    <h3 data-keywords="images photos screenshots attachments paste">Pictures</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('![[photo.png]]')}<td>A picture from anywhere in the vault</td></tr>
        <tr>{@render example('![[photo.png|300]]')}<td>The same, 300 pixels wide</td></tr>
        <tr>{@render example('![description](pics/photo.png)')}<td>A picture, by its path from this note</td></tr>
      </tbody>
    </table>
    <p class="note">
      Paste a picture or drag one in, and it's saved to an <code>attachments</code> folder in the vault and added
      to the note.
    </p>
    <p class="note">
      Press <kbd>Ctrl+Alt+S</kbd> in any tool for a screenshot of it. It's added to the end of the last note you had
      open, or to a note called Screenshots if you haven't opened one yet.
    </p>
    <p class="note">
      Click a picture to see it large. Scroll to zoom in and out, drag to move around, and double-click to zoom in on
      a spot or go back to the whole picture. <kbd>+</kbd>, <kbd>-</kbd> and <kbd>0</kbd> work too, and
      <kbd>Esc</kbd> closes it. To change or delete a picture, point at it and click <strong>Edit</strong>.
    </p>
    <p class="note">
      To move a picture to another note, point at it and click <strong>Move to note…</strong>, then pick the note.
      It goes on the end of that note.
    </p>

    <h3 data-keywords="hashtags labels">Tags</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('#project')}<td>A tag, listed in the Tags panel on the right</td></tr>
        <tr>{@render example('#project/idea')}<td>A tag with a part after the slash, listed by its full name</td></tr>
      </tbody>
    </table>
    <p class="note">Ctrl+click a tag to see every note that has it. Capital letters don't make a different tag.</p>

    <h3 data-keywords="split side by side">Tabs and panes</h3>
    <p class="note">
      Each note opens in its own tab, and has its own back and forward. Open two notes side by side with the split
      button above the note, by right-clicking one in the list, or with Ctrl+Shift+click on a link. Drag tabs to
      reorder them or to move them to the other pane. A note is only ever open in one tab, so picking it again
      goes to that tab.
    </p>

    <h3 data-keywords="map connections color colour circle orb">Graph view</h3>
    <p class="note">
      The graph shows each note as a circle, tied to the Vault circle in the middle. With nodes shown, it goes Vault,
      then node, then note, and each node's notes gather around it. Bigger circles are bigger files.
      Linked notes pull together and everything else spreads out until it comes to rest. Drag a circle to move it: it
      stays where you put it, and the graph opens the way you left it. Reset layout lays it all out again. Scroll to
      zoom, drag the background to move around, and click a note to open it. Hover over one to see what it's connected
      to. The buttons along the top find a note, show only what's near the one you were last in, and add nodes (as
      dashed circles) or notes with no links.
    </p>
    <p class="note">
      Right-click a circle to change its color. A note can be colored by itself or along with everything in its node,
      and Automatic goes back to the color it had. The colors are saved in the vault's folder, and stay with notes you
      rename or move in the app.
    </p>

    <h3 data-keywords="backup restore zip undo lost">Backups</h3>
    <p class="note">
      While the app is open, the whole vault is zipped once a day, if anything in it has changed, into the Vault
      Backups folder in Documents. Backups older than 30 days are deleted, but the newest is always kept. To get a
      note back, open the folder from Settings → Vault and unzip the day you want. The folder, how long backups are
      kept and Back up now are there too.
    </p>

    <h3 data-keywords="shortcuts hotkeys keybindings">Keyboard and mouse</h3>
    <table class="keys">
      <tbody>
        <tr><td><kbd>Ctrl+click</kbd></td><td>Follow a link</td></tr>
        <tr><td><kbd>Ctrl+Shift+click</kbd></td><td>Follow a link in the other pane</td></tr>
        <tr><td><kbd>Ctrl+K</kbd></td><td>Command palette, for anywhere in the app</td></tr>
        <tr><td><kbd>Ctrl+Alt+S</kbd></td><td>Screenshot of the tool you're in, added to the last note you had open</td></tr>
        <tr><td><kbd>Ctrl+N</kbd></td><td>New note</td></tr>
        <tr><td><kbd>Ctrl+D</kbd></td><td>Today's note</td></tr>
<tr><td><kbd>Ctrl+O</kbd></td><td>Go to a note by name</td></tr>
        <tr><td><kbd>Ctrl+Shift+F</kbd></td><td>Search the text of all notes</td></tr>
        <tr><td><kbd>Ctrl+L</kbd> / <kbd>Ctrl+Shift+L</kbd></td><td>Link to a file or a folder</td></tr>
        <tr><td><kbd>Ctrl+Shift+K</kbd></td><td>Color the selected text</td></tr>
        <tr><td><kbd>Tab</kbd></td><td>Get out of colored text, or pick from a list of suggestions</td></tr>
        <tr><td><kbd>Ctrl+G</kbd></td><td>Graph view</td></tr>
        <tr><td><kbd>Ctrl+W</kbd></td><td>Close the tab</td></tr>
        <tr><td><kbd>Ctrl+Tab</kbd> / <kbd>Ctrl+Shift+Tab</kbd></td><td>Next and previous tab</td></tr>
        <tr><td><kbd>Ctrl+\</kbd></td><td>Split into two panes, or back to one</td></tr>
        <tr><td>Middle-click a tab</td><td>Close it</td></tr>
        <tr><td><kbd>Alt+Left</kbd> / <kbd>Alt+Right</kbd></td><td>Back and forward in this tab</td></tr>
        <tr><td><kbd>Ctrl+Z</kbd> / <kbd>Ctrl+Y</kbd></td><td>Undo and redo, for as long as the tab is open</td></tr>
        <tr><td>Right-click in the list</td><td>Rename, delete, or add to a node</td></tr>
        <tr><td>Drag in the list</td><td>Move a note or node, and links keep working</td></tr>
      </tbody>
    </table>
    </div>
  </div>
</Modal>

<style>
  /* The modal's content area clips rather than scrolls, so this fills it, with the
     search box fixed at the top and the sections scrolling below. */
  .help {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    font-size: 13px;
    color: var(--text-main);
  }
  .search { flex: none; padding: 12px 20px; border-bottom: 1px solid var(--border); }
  .search input {
    box-sizing: border-box;
    width: 100%;
    padding: 6px 10px;
    font: inherit;
    color: var(--text-main);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .search input:focus { outline: none; border-color: var(--border-focus); }
  .none { margin: 0; padding: 20px; color: var(--text-muted); }
  .sections { flex: 1; min-height: 0; padding: 0 20px 20px; overflow-y: auto; }
  :global(::highlight(vault-help-match)) { background-color: rgba(250, 204, 21, 0.4); }
  .intro { margin: 16px 0 4px; line-height: 1.5; }
  h3 { margin: 20px 0 6px; font-size: 14px; font-weight: 600; }
  table { width: 100%; border-collapse: collapse; table-layout: fixed; }
  th {
    padding: 4px 8px;
    text-align: left;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    border-bottom: 1px solid var(--border);
  }
  td { padding: 6px 8px; border-bottom: 1px solid var(--border); vertical-align: middle; overflow-wrap: anywhere; }
  code { font-size: 12px; }
  .typed code { user-select: text; white-space: pre-wrap; }
  .block { display: block; }
  .note { margin: 8px 0 0; color: var(--text-muted); font-size: 12px; line-height: 1.5; }
  .inline-code { font-family: 'Fira Code', monospace; font-size: 0.9em; background: var(--bg-input); padding: 1px 4px; border-radius: 3px; }
  .h1 { font-size: 20px; font-weight: 700; }
  .h2 { font-size: 17px; font-weight: 700; }
  .h3 { font-size: 15px; font-weight: 600; }
  .quote { display: block; border-left: 3px solid var(--border-focus); padding-left: 10px; color: var(--text-muted); }
  .rule { display: block; height: 1px; background: var(--text-muted); }
  .code-block { display: block; padding: 6px 10px; background: var(--bg-input); font-family: 'Fira Code', monospace; font-size: 12px; }
  .keyword { color: #569cd6; }
  .number { color: #4fa873; }
  .link { color: var(--border-focus); text-decoration: underline; }
  .missing { text-decoration: underline dashed; }
  .ambiguous { color: #d97706; text-decoration: underline dotted; }
  kbd { font-family: inherit; font-size: 12px; font-weight: 600; }
  .keys td:first-child { width: 42%; }
</style>
