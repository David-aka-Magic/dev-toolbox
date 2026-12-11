# Dev Toolkit

An all-in-one desktop app for everyday development work, with a terminal, file manager, editor, planner and more in a single window. Built with [Tauri 2](https://tauri.app), [Svelte 5](https://svelte.dev) and Rust.

> **Note:** This project is under active development and will change often until 1.0. It is built and tested on Windows.

## Features

| Tool | What it does |
| --- | --- |
| **Terminal** | Tabbed terminal with PowerShell, Command Prompt, Git Bash and WSL; in PowerShell, the folder tree beside it follows `cd` and opens the folder you're in, so you can see its files without `ls`. Split a tab to run an app and type commands side by side: the split buttons next to **+** (or Alt+Shift++ and Alt+Shift+-) add a terminal to the right or below, in the same folder if it's PowerShell, and the split icons in the **+** menu open a different shell beside it. Or drag a tab into another one, to mix PowerShell, WSL, Git Bash and Command Prompt in a tab; drag a terminal by its bar to move it, or up to the tabs to give it its own again. What's running keeps running. Drag the line between them to resize, go between them with Alt and the arrow keys, and close one with Ctrl+Shift+W. Save the commands you use a lot under **Commands** in the side bar, and click one to run it in the terminal you're using, or only type it in for you to finish; right-click it to run it in a new tab, change it or move it. A command can be tied to a folder: it's at the top of the list when you `cd` into that folder (in PowerShell), and from anywhere else it's under **Other folders**, where clicking it opens a new tab in its folder |
| **File Manager** | Browse files in grid, list or details view, with search, thumbnails, Git status and a folder tree with file type icons and guide lines. The side bar on the left is for going straight to things, and the one on the right for looking around in your drives; either can be made smaller. The button next to Back shrinks the left one to icons and back, and dragging its edge makes it any width. **Places**, on the left, goes to your Desktop, Downloads, Documents, Pictures, Music, Videos and the Recycle Bin, where deleted files can be put back or deleted for good; drag files onto it to delete them. Pin favorite folders and files with the pin button next to the address bar or by right-clicking them; they show on the left under Places, and the arrow next to it lists them all. Each section of the side bars (Places, Pinned and Playlists on the left, Drives and Recent on the right) can be closed by clicking its name. Drag the line between Drives and Recent to resize them, and double-click it for the usual sizes. Hidden files, like `.env` and `AppData`, show when that's turned on in Settings. Right-click a folder, or the empty space in one, to open a terminal there, and anything to copy its path (all of them when several are selected). **Open With…** opens a file or a whole folder in another app. Files get the apps that Windows has for their type, and folders and text files get the code editors on your computer, like VS Code, Zed and the JetBrains ones. Any other app can be chosen too. The one a folder was last opened in gets its own place in the menu. What's in the side bars can be right-clicked too: to open, pin, copy, rename, delete and more on the right, and on the left to open things, copy their path, move or unpin your pins, or empty the Recycle Bin |
| **Editor** | Tabbed text editor with syntax highlighting |
| **Media Viewer** | View images, play videos, read PDFs, and play MP3, WAV, FLAC and M4A files with a sound wave you can click to jump around in and bars that move with the music. Go to the next or previous file in the folder without closing it, in the order the file explorer shows: Left and Right for pictures and videos, which are mixed together, and N and P for those, sound files and PDFs. Scroll to zoom pictures and videos and drag to move around; the fit button in a video's bar (or **0**) makes it fill the window again, and double-clicking a picture zooms in or back out. Songs play one after another, with shuffle and repeat. Make playlists by right-clicking songs in the file explorer, or from the list in the player, where you can drag songs into order; play one from the file explorer's side bar. PDFs scroll from page to page, with text you can select and search (Ctrl+F), zoom (Ctrl and the mouse wheel), links that work, and a box to jump to a page; Left and Right turn the pages. PDFs with a password ask for it. To print one or fill in a form, use the button that opens it in the default app |
| **Vault** | Linked notes in plain Markdown that render as you type, organized into folders called nodes, with colored text (press Tab to get out of the braces), clickable task lists, tables, pictures you can paste in, and tags. Link with `[[Note name]]` or to files and folders on your computer. Work in tabs and two side-by-side panes, with an outline, backlinks and tags on the side, and a graph of how your notes link together, with every note tied to the Vault (through its node, when nodes are shown), circles sized by file size, and circles you can drag into place or right-click to change their color, one at a time or a whole node at once. Each vault can have its own named text colors, and is backed up once a day as a zip in `Documents\Vault Backups` (kept for 30 days; see Settings → Vault). Code blocks can go on a sticky note or run in the terminal, including Python and Lua. **Today's note** opens a note for the day, with a calendar beside it and that day's events, tasks and Gantt work. Tasks from the Planner can be added to a daily note, and checklist items in any note can be added to the Planner; ticking one then ticks the other. The ? button lists the Markdown and shortcuts, with a search. Kept in `Documents\Vault` |
| **Planner** | Calendar with day and week views, events, tasks and time blocks. Gantt tasks and milestones appear on it too, with a toggle for each project, and clicking one opens it in the chart. **Daily note** beside a day opens that day's note in the Vault, and a task's menu can add it to today's |
| **Sticky Notes** | Arrange small, medium or large notes on a board, or drag them off it to float on top of anything on your screen. Drop a note on another to stack them, on the board or floating, then flip through, take one out or spread the stack out; notes taken out stay tied to their stack, and **Stack again** puts it back together. A whole stack can be dragged off the board to float too. A note holds what fits on it; when one is full, **New note →** carries on writing on a new note on top of it. Start a line with `- [ ]` to make a checklist: Enter adds the next item, and clicking a box ticks it off. Wrap code in ``` to highlight it, and send command blocks, even multi-line scripts, to a new terminal tab. Link to a Vault note with `[[Note name]]`, and link back from the Vault the same way |
| **Gantt Chart** | Create projects and lay out their tasks on a timeline |
| **API Tester** | Send HTTP requests to any server, including ones that don't allow requests from web pages (CORS), and save them in collections. Write variables like `{{baseUrl}}` and `{{token}}` in the address, parameters, headers or body, give them a value for each environment (Local and Staging to start with), and switch between those with the list at the top |
| **SQL** | Connect to a running Postgres database, such as one in Docker. Browse and edit tables, or run queries. **History** lists the queries you've run on each connection, with when, how long they took and whether they failed. Click one to open it, or run it again from there. Star the ones you want to keep as favorites, and give them names |
| **Docker** | Run databases in Docker without typing commands: Postgres, MySQL, MariaDB, MongoDB and Redis. **New database** fills in a name, free port and password for you, downloads what's needed and starts it, reachable from this computer only. See which are running, start, stop and restart them, read their logs, copy their connection details or URL, open their own command line in the terminal, or open a Postgres one in the SQL tool with one click. Deleting one keeps its data unless you choose to delete that too. Databases from Docker Compose and your other containers show up as well, and Docker itself can be started and stopped from here. Needs [Docker Desktop](#docker-desktop-optional) |
| **Git** | See what's changed in a repository, with diffs. **History** draws the commits of all branches, or only the one you're on, as a graph with its branches, merges and tags; click a commit to see its message and what it changed in each file. Click the branch's name at the top to find and switch to another one, including those that are only on the remote, or to make a new one. You can also right-click a commit to start a branch there. When switching would overwrite changes you haven't committed, they can be set aside, with a button to bring them back once you're on that branch again. Files open in the Editor are read again after a switch |
| **System Monitor** | Live CPU, memory, disk, network, process and GPU stats. **Ports** lists what's listening on which port: the program, the folder it was started in, and whether only this computer or your whole network can reach it. Type a number to see what's using that port, and click **Kill** to free it. Ports of Docker containers show the container's name, and stop only that container. **Storage** on a drive shows what its space is going to, like a phone does: photos, videos, music, documents, games, apps, developer files and more, with the biggest folders and files in each |
| **Dev Utilities** | JSON, Base64/URL, JWT, UUID, hash, timestamp, regex, text diff and color tools |

Press **Ctrl+K** anywhere to open the command palette and type what you want to do, so you can work without the mouse. It finds tools, settings, themes, Vault notes and commands for the tool you're in, and from any tool it can also:

- **Open a project**, then show its folder, find a file in it, or open it in a terminal, Git or another app. Projects are the Git repositories in your user folder and beside the folders you have open.
- **Open a file** by its name, or type a full path to go right to it.
- **Start, stop or restart a container**, such as with "start postgres", see its logs, or open a Postgres one in the SQL tool.
- **Add a sticky note, task, event, note or API request**, or complete a task.
- **Run a saved command, switch Git branches, connect to a database, switch API environments or free a port**.

Commands that end in … ask for something next. **Enter** picks, and **Esc** goes back a step or closes the palette.

Press **Ctrl+Alt+S** in any tool to take a screenshot of it. It's saved in the Vault and added to the end of the last note you had open (or to a Screenshots note). To move a picture to a different note, point at it in the Vault and click **Move to note…**.

Click any picture in the Vault to see it large: scroll to zoom, drag to move around, double-click to zoom in on a spot or back out, and press **Esc** to close it. To change or delete a picture, point at it and click **Edit**.

To reorder the tools in the bar on the left, hold a tool's button and drag it up or down, or press **Alt+Up** / **Alt+Down** on the one that has focus.

Fonts, note sizes and most other behavior can be changed in **Settings**, where you can also build your own themes from your color palette.

## Requirements

### FFmpeg

FFmpeg is used for video thumbnails and previews, for playing video formats other than MP4, WebM and Ogg, and for playing Apple Lossless M4A files. Everything else works without it.

**The app can install it for you.** If FFmpeg isn't found the first time the app opens, a setup window offers to install it with one click. You can also do it later in **Settings → General**, or from a video or sound file that needs it. It's a download of about 120 MB, needs no administrator rights or restart, and is kept in `%LOCALAPPDATA%\com.dcarl.dev-toolkit\ffmpeg`.

FFmpeg is not bundled with the app. It is downloaded from [gyan.dev's builds on GitHub](https://github.com/GyanD/codexffmpeg/releases), which are under the GPL, and checked against a known SHA-256 before it's used. The version is set at the top of `src-tauri/src/ffmpeg.rs`.

If you already have FFmpeg, the app uses that instead. To install it yourself with winget:

```powershell
winget install Gyan.FFmpeg
```

The app looks for `ffmpeg` on your `PATH` first, then in these locations, then where winget puts it:

```text
C:\ffmpeg\ffmpeg.exe
C:\ffmpeg\bin\ffmpeg.exe
C:\Program Files\ffmpeg\bin\ffmpeg.exe
C:\Program Files (x86)\ffmpeg\bin\ffmpeg.exe
```

If the app is open while you install FFmpeg, click **Check again** in **Settings → General**. If it still isn't found, restart the app.

### PowerShell 7 (recommended)

The terminal uses PowerShell 7 when it is available and otherwise falls back to Windows PowerShell.

```powershell
winget install Microsoft.PowerShell
```

### Docker Desktop (optional)

Only the Docker tool needs it. The tool runs the same `docker` commands you would type in a terminal.

```powershell
winget install Docker.DockerDesktop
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

To try the FFmpeg setup on a computer that already has FFmpeg, set `DEV_TOOLKIT_IGNORE_FFMPEG` first. It only works in development mode, and makes the app use only an FFmpeg it installed itself. The setup window opens until it has been closed once:

```powershell
$env:DEV_TOOLKIT_IGNORE_FFMPEG = "1"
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
