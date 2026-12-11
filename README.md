# Dev Toolkit

An all-in-one desktop app for everyday development work, with a terminal, file manager, editor, planner and more in a single window. Built with [Tauri 2](https://tauri.app), [Svelte 5](https://svelte.dev) and Rust.

> **Note:** This project is under active development and will change often until 1.0. It is built and tested on Windows.

## Features

| Tool | What it does |
| --- | --- |
| **Terminal** | Tabbed terminal with PowerShell, Command Prompt, Git Bash and WSL; in PowerShell, the folder tree beside it follows `cd` and opens the folder you're in, so you can see its files without `ls`. Split a tab to run an app and type commands side by side: the split buttons next to **+** (or Alt+Shift++ and Alt+Shift+-) add a terminal to the right or below, in the same folder if it's PowerShell, and the split icons in the **+** menu open a different shell beside it. Or drag a tab into another one, to mix PowerShell, WSL, Git Bash and Command Prompt in a tab; drag a terminal by its bar to move it, or up to the tabs to give it its own again. What's running keeps running. Drag the line between them to resize, go between them with Alt and the arrow keys, and close one with Ctrl+Shift+W |
| **File Manager** | Browse files in grid, list or details view, with search, thumbnails, Git status and a folder tree with file type icons and guide lines. Pin favorite folders and files with the pin button next to the address bar or by right-clicking them; they show at the top of the side bar, and the arrow next to it lists them all. Each section of the side bar (Pinned, Playlists, Drives and Recent) can be closed by clicking its name, and resized by dragging the line above it; double-click a line for the usual sizes. Right-click a folder, or the empty space in one, to open a terminal there |
| **Editor** | Tabbed text editor with syntax highlighting |
| **Media Viewer** | View images, play videos, read PDFs, and play MP3, WAV, FLAC and M4A files with a sound wave you can click to jump around in and bars that move with the music. Go to the next or previous file in the folder without closing it, in the order the file explorer shows: Left and Right for pictures and videos, which are mixed together, and N and P for those, sound files and PDFs. Scroll to zoom pictures and videos and drag to move around; the fit button in a video's bar (or **0**) makes it fill the window again, and double-clicking a picture zooms in or back out. Songs play one after another, with shuffle and repeat. Make playlists by right-clicking songs in the file explorer, or from the list in the player, where you can drag songs into order; play one from the file explorer's side bar. PDFs scroll from page to page, with text you can select and search (Ctrl+F), zoom (Ctrl and the mouse wheel), links that work, and a box to jump to a page; Left and Right turn the pages. PDFs with a password ask for it. To print one or fill in a form, use the button that opens it in the default app |
| **Vault** | Linked notes in plain Markdown that render as you type, organized into folders called nodes, with colored text, clickable task lists, tables, pictures you can paste in, and tags. Link with `[[Note name]]` or to files and folders on your computer. Work in tabs and two side-by-side panes, with an outline, backlinks and tags on the side, and a graph of how your notes link together, with every note tied to the Vault (through its node, when nodes are shown), circles sized by file size, and circles you can drag into place. Each vault can have its own named text colors, and is backed up once a day as a zip in `Documents\Vault Backups` (kept for 30 days; see Settings → Vault). Code blocks can go on a sticky note or run in the terminal, including Python and Lua. The ? button lists the Markdown and shortcuts, with a search. Kept in `Documents\Vault` |
| **Planner** | Calendar with day and week views, events, tasks and time blocks. Gantt tasks and milestones appear on it too, with a toggle for each project, and clicking one opens it in the chart |
| **Sticky Notes** | Arrange small, medium or large notes on a board, or drag them off it to float on top of anything on your screen. Drop a note on another to stack them, on the board or floating, then flip through, take one out or spread the stack out; notes taken out stay tied to their stack, and **Stack again** puts it back together. A whole stack can be dragged off the board to float too. A note holds what fits on it; when one is full, **New note →** carries on writing on a new note on top of it. Wrap code in ``` to highlight it, and send command blocks, even multi-line scripts, to a new terminal tab. Link to a Vault note with `[[Note name]]`, and link back from the Vault the same way |
| **Gantt Chart** | Create projects and lay out their tasks on a timeline |
| **API Tester** | Send HTTP requests and save them in collections |
| **SQL** | Connect to a running Postgres database, such as one in Docker. Browse and edit tables, or run queries |
| **Git** | See repository status and diffs |
| **System Monitor** | Live CPU, memory, disk, network, process and GPU stats. **Storage** on a drive shows what its space is going to, like a phone does: photos, videos, music, documents, games, apps, developer files and more, with the biggest folders and files in each |
| **Dev Utilities** | JSON, Base64/URL, JWT, UUID, hash, timestamp, regex, text diff and color tools |

Press **Ctrl+K** anywhere to open the command palette, which finds tools, settings, themes, Vault notes and commands for the tool you're in.

Press **Ctrl+Alt+S** in any tool to take a screenshot of it. It's saved in the Vault and added to the end of the last note you had open (or to a Screenshots note). To move a picture to a different note, point at it in the Vault and click **Move to note…**.

Click any picture in the Vault to see it large: scroll to zoom, drag to move around, double-click to zoom in on a spot or back out, and press **Esc** to close it. To change or delete a picture, point at it and click **Edit**.

To reorder the tools in the bar on the left, hold a tool's button and drag it up or down, or press **Alt+Up** / **Alt+Down** on the one that has focus.

Fonts, note sizes and most other behavior can be changed in **Settings**, where you can also build your own themes from your color palette.

## Requirements

### FFmpeg

**FFmpeg must be installed separately** because it is not bundled with the app. It is used for video thumbnails and previews, for playing video formats other than MP4, WebM and Ogg, and for playing Apple Lossless M4A files. Everything else works without it.

The easiest way to install it is with winget:

```powershell
winget install Gyan.FFmpeg
```

The app looks for `ffmpeg` on your `PATH` first, then in these locations:

```text
C:\ffmpeg\ffmpeg.exe
C:\ffmpeg\bin\ffmpeg.exe
C:\Program Files\ffmpeg\bin\ffmpeg.exe
C:\Program Files (x86)\ffmpeg\bin\ffmpeg.exe
```

Restart the app after installing FFmpeg so it can find it.

### PowerShell 7 (recommended)

The terminal uses PowerShell 7 when it is available and otherwise falls back to Windows PowerShell.

```powershell
winget install Microsoft.PowerShell
```

### Python and Lua (optional)

Python and Lua code blocks in the Vault and on sticky notes need the language installed to run. Nothing else uses them.

```powershell
winget install Python.Python.3.12
```

## Building from source

You will need:

- [Bun](https://bun.sh)
- [Rust](https://www.rust-lang.org/tools/install)
- The [Tauri system prerequisites](https://tauri.app/start/prerequisites/)

Clone the repository and install the dependencies:

```powershell
git clone https://github.com/David-aka-Magic/dev-toolbox.git
cd dev-toolbox
bun install
```

Run the app in development mode:

```powershell
bun run tauri dev
```

Or create a release build, which is written to `src-tauri/target/release/bundle`:

```powershell
bun run tauri build
```

## Project layout

```text
src/            Svelte frontend
  components/   UI for each tool
  lib/          Shared stores and helpers
  routes/       Main window and pop-out windows
src-tauri/      Rust backend and Tauri configuration
```

## Data storage

App data, including the SQLite databases for the Planner, Gantt Chart and Sticky Notes, is stored under:

```text
%APPDATA%\com.dcarl.dev-toolkit\
```

Vault notes are kept separately, in `Documents\Vault`.

## Roadmap

- Continued feature development toward a 1.0 release
- After 1.0, active development will move to feature branches, with the main branch reserved for stable releases

## Known bugs

- Letter spacing in terminal
- File manager right click not behaving properly

## License

MIT

File and folder icons are from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) (MIT).

PDFs are shown with [PDF.js](https://mozilla.github.io/pdf.js/) (Apache-2.0).
