<script lang="ts">
  import Modal from '../ui/Modal.svelte';

  let { open = false, onclose }: { open?: boolean; onclose: () => void } = $props();
</script>

{#snippet example(typed: string)}
  <td class="typed"><code>{typed}</code></td>
{/snippet}

<Modal {open} title="Vault help" width="620px" height="80vh" on:close={onclose}>
  <div class="help">
    <p class="intro">
      Notes are written in Markdown: plain text with a few symbols for formatting. Type the symbols and
      the text changes as you go. They reappear on the line your cursor is on, so you can edit them.
    </p>

    <h3>Text</h3>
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

    <h3>Colored text</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('{red: careful here}')}<td><span style="color: #ef4444">careful here</span></td></tr>
        <tr>{@render example('{#ff8800: my own color}')}<td><span style="color: #ff8800">my own color</span></td></tr>
      </tbody>
    </table>
    <p class="note">
      Type <code>color:</code> or <code>--color</code> to pick from a list, or carry on with a hex code. To color words
      you've already written, select them and use the Color button above the note, or Ctrl+Shift+K. The colors with
      names are red, orange, yellow, green, teal, blue, purple, pink and gray. Other Markdown apps show this as the
      text you typed, braces included.
    </p>

    <h3>Headings</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('# Big heading')}<td class="h1">Big heading</td></tr>
        <tr>{@render example('## Medium heading')}<td class="h2">Medium heading</td></tr>
        <tr>{@render example('### Small heading')}<td class="h3">Small heading</td></tr>
      </tbody>
    </table>

    <h3>Lists, quotes and dividers</h3>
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

    <h3>Code blocks</h3>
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

    <h3>Links between notes</h3>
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

    <h3>Links to websites</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('[Example](https://example.com)')}<td><span class="link">Example</span></td></tr>
        <tr>{@render example('https://example.com')}<td><span class="link">https://example.com</span></td></tr>
      </tbody>
    </table>

    <h3>Links to files and folders</h3>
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

    <h3>Task lists</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('- [ ] to do')}<td><input type="checkbox" disabled /> to do</td></tr>
        <tr>{@render example('- [x] done')}<td><input type="checkbox" checked disabled /> <s>done</s></td></tr>
      </tbody>
    </table>
    <p class="note">Click a box to tick it, without having to edit the line.</p>

    <h3>Tables</h3>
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

    <h3>Pictures</h3>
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

    <h3>Tags</h3>
    <table>
      <thead><tr><th>Type this</th><th>To get</th></tr></thead>
      <tbody>
        <tr>{@render example('#project')}<td>A tag, listed in the Tags panel on the right</td></tr>
        <tr>{@render example('#project/idea')}<td>A tag with a part after the slash, listed by its full name</td></tr>
      </tbody>
    </table>
    <p class="note">Ctrl+click a tag to see every note that has it. Capital letters don't make a different tag.</p>

    <h3>Tabs and panes</h3>
    <p class="note">
      Each note opens in its own tab, and has its own back and forward. Open two notes side by side with the split
      button above the note, by right-clicking one in the list, or with Ctrl+Shift+click on a link. Drag tabs to
      reorder them or to move them to the other pane. A note is only ever open in one tab, so picking it again
      goes to that tab.
    </p>

    <h3>Graph view</h3>
    <p class="note">
      The graph shows your notes from the top down: each note sits above the notes it links to. A dashed line runs
      back up, where notes link around in a loop. Scroll to zoom, drag to move around, and click a note to open it.
      Hover over one to see what it's connected to. The buttons along the top find a note, show only what's near the
      one you were last in, and add nodes or notes with no links.
    </p>

    <h3>Keyboard and mouse</h3>
    <table class="keys">
      <tbody>
        <tr><td><kbd>Ctrl+click</kbd></td><td>Follow a link</td></tr>
        <tr><td><kbd>Ctrl+Shift+click</kbd></td><td>Follow a link in the other pane</td></tr>
        <tr><td><kbd>Ctrl+N</kbd></td><td>New note</td></tr>
        <tr><td><kbd>Ctrl+O</kbd></td><td>Go to a note by name</td></tr>
        <tr><td><kbd>Ctrl+Shift+F</kbd></td><td>Search the text of all notes</td></tr>
        <tr><td><kbd>Ctrl+L</kbd> / <kbd>Ctrl+Shift+L</kbd></td><td>Link to a file or a folder</td></tr>
        <tr><td><kbd>Ctrl+Shift+K</kbd></td><td>Color the selected text</td></tr>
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
</Modal>

<style>
  /* The modal's content area clips rather than scrolls, so this fills it and scrolls itself. */
  .help {
    position: absolute;
    inset: 0;
    padding: 20px;
    overflow-y: auto;
    font-size: 13px;
    color: var(--text-main);
  }
  .intro { margin: 0 0 4px; line-height: 1.5; }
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
