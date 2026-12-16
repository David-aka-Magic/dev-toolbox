# Dev Toolkit

An all-in-one desktop app for everyday development work, with a terminal, file manager, editor, planner and more in a single window. Built with [Tauri 2](https://tauri.app), [Svelte 5](https://svelte.dev) and Rust.

> **Note:** This project is under active development and will change often until 1.0. It is built and tested on Windows.

## Features

| Tool | What it does |
| --- | --- |
| **Project** | The project you're in, on one page of tiles. **Folder** shows what's in its main folder with Git's marks: click a folder to go into it and a file to open it in the Editor, or open the folder in the File Manager or a terminal. **Gantt** draws a small chart of its tasks, how far along they are and where today is. **Vault** lists the notes in its nodes, to open with a click. **Snippets** shows each one's language, tags and first lines, with a Copy button. **Databases** tries each connection when the page opens and shows whether it's reachable. **Docker** shows whether its containers are running and on which ports, with Start, Stop and, for Postgres, SQL buttons. **Logs** lists its log files, with how many errors and warnings the open ones have. **Time** shows the time spent on it today and this week (everyone's on a shared project, with yours apart), starts and stops a timer for it, and **Open tracker** opens the Time Tracker on just this project. **Customize** lays the tiles out on a grid of 12 columns, for each project: drag a tile anywhere, drag its corner to make it wider, narrower, taller or shorter, give it another color from the usual swatches, your own palettes from **Dev Utilities → Color** or any color at all, and hide the ones you don't need. Tiles push others out of the way and rise to fill gaps above them. The **?** button explains what a project does and how to link things from each tool. Outside a project, it lists your projects and what each one links to. See [Projects](#projects) |
| **Terminal** | Tabbed terminal with PowerShell, Command Prompt, Git Bash and WSL; in PowerShell, the folder tree beside it follows `cd` and opens the folder you're in, so you can see its files without `ls`. Split a tab to run an app and type commands side by side: the split buttons next to **+** (or Alt+Shift++ and Alt+Shift+-) add a terminal to the right or below, in the same folder if it's PowerShell, and the split icons in the **+** menu open a different shell beside it. Or drag a tab into another one, to mix PowerShell, WSL, Git Bash and Command Prompt in a tab; drag a terminal by its bar to move it, or up to the tabs to give it its own again. What's running keeps running. Drag the line between them to resize, go between them with Alt and the arrow keys, and close one with Ctrl+Shift+W. Save the commands you use a lot under **Commands** in the side bar, and click one to run it in the terminal you're using, or only type it in for you to finish; right-click it to run it in a new tab, change it or move it. A command can be tied to a folder: it's at the top of the list when you `cd` into that folder (in PowerShell), and from anywhere else it's under **Other folders**, where clicking it opens a new tab in its folder |
| **File Manager** | Browse files in grid, list or details view, with search, thumbnails, Git status and a folder tree with file type icons and guide lines. The folder on screen updates by itself when files are added, changed, renamed or deleted in it, by this app or any other, and the round arrow next to Back and Forward (or F5) reads it again. Besides the Back and Forward buttons, the back and forward buttons on the side of a mouse work, as do Alt+Left and Alt+Right. The side bar on the left is for going straight to things, and the one on the right for looking around in your drives; either can be made smaller. The button next to Back shrinks the left one to icons and back, and dragging its edge makes it any width. **Places**, on the left, goes to your Desktop, Downloads, Documents, Pictures, Music, Videos and the Recycle Bin, where deleted files can be put back or deleted for good; drag files onto it to delete them. Pin favorite folders and files with the pin button next to the address bar or by right-clicking them; they show on the left under Places, and the arrow next to it lists them all. Each section of the side bars (Places, Pinned and Playlists on the left, Drives and Recent on the right) can be closed by clicking its name. Drag the line between Drives and Recent to resize them, and double-click it for the usual sizes. Hidden files, like `.env` and `AppData`, show when that's turned on in Settings. Right-click a folder, or the empty space in one, to open a terminal there, and anything to copy its path (all of them when several are selected). **Open With…** opens a file or a whole folder in another app. Files get the apps that Windows has for their type, and folders and text files get the code editors on your computer, like VS Code, Zed and the JetBrains ones. Any other app can be chosen too. The one a folder was last opened in gets its own place in the menu. What's in the side bars can be right-clicked too: to open, pin, copy, rename, delete and more on the right, and on the left to open things, copy their path, move or unpin your pins, or empty the Recycle Bin |
| **Editor** | Tabbed text editor with syntax highlighting |
| **Media Viewer** | View images, play videos, read PDFs, and play MP3, WAV, FLAC and M4A files with a sound wave you can click to jump around in and bars that move with the music. Go to the next or previous file in the folder without closing it, in the order the file explorer shows: Left and Right for pictures and videos, which are mixed together, and N and P for those, sound files and PDFs. Scroll to zoom pictures and videos and drag to move around; the fit button in a video's bar (or **0**) makes it fill the window again, and double-clicking a picture zooms in or back out. Songs play one after another, with shuffle and repeat. Make playlists by right-clicking songs in the file explorer, or from the list in the player, where you can drag songs into order; play one from the file explorer's side bar. PDFs scroll from page to page, with text you can select and search (Ctrl+F), zoom (Ctrl and the mouse wheel), links that work, and a box to jump to a page; Left and Right turn the pages. PDFs with a password ask for it. To print one or fill in a form, use the button that opens it in the default app. **Edit** a picture with the pencil button below it (or E), or with **Edit Picture** when right-clicking it in the File Manager: crop it (freely or to a shape like square or 16:9), turn and flip it, resize it, change its brightness, contrast and saturation, and draw on it with a pen, arrows, boxes, circles and text, or blur parts of it to hide things like names and passwords. What you draw can be clicked to move it, change its color or size, or delete it, until you save. **Save a copy** puts the edited picture next to the original as `name (edited).png`; the arrow next to it picks PNG, JPEG or WebP, saves over the original, or saves somewhere else. **Edit** a sound file with the pencil button in the player (or E), or with **Edit Audio** when right-clicking it: drag over the sound wave to select a part, then cut it, trim to it, or turn it up or down (Up and Down). The yellow volume line can be dragged anywhere to make points that turn the sound up or down from there; double-click adds or removes one. **Even out** turns quiet parts up and loud parts down towards one level, leaving pauses alone, and **Tame loud parts** turns down only what gets louder than a set level, like a shout or a laugh; both work on the selection, or on everything without one, and make volume points you can still change. **Match level** brings a selected part to the same level as the rest. Also: an overall volume, **Normalize**, fade in and out, undo, and **Original** (B) to hear it as it was. Red marks show where it would distort. Saving works as for pictures, as MP3, M4A, OGG, Opus, FLAC or WAV, and needs FFmpeg. **Edit** a video with the pencil button in the player (or E), or with **Edit Video** when right-clicking it. The timeline has a lane of small pictures and one lane for each sound track, so an OBS recording's desktop sound and microphone can be changed apart: mute one, turn it up or down, or use the same volume line, **Even out**, **Tame loud parts** and **Match level** as the sound editor on it. Select a part to cut it or trim to it (I and O set the start and end; Left and Right move a picture at a time). Playing applies the edits. **Save a copy** writes `name (edited).mp4` or `.mkv`, as H.264 or HEVC, using the graphics card (NVIDIA, AMD or Intel) when it can; the sound tracks can be kept separate, for editing further in a program like Premiere, or mixed into one for sharing. When only the ends are trimmed, **Quick save** keeps the picture as it is and takes seconds. MKV and MOV videos play in the viewer too: they're put into an MP4 box first, which is quick when the picture doesn't need converting |
| **Vault** | Linked notes in plain Markdown that render as you type, organized into folders called nodes, with colored text (press Tab to get out of the braces), clickable task lists, tables, pictures you can paste in, and tags. Link with `[[Note name]]` or to files and folders on your computer. Work in tabs and two side-by-side panes, with an outline, backlinks and tags on the side, and a graph of how your notes link together, with every note tied to the Vault (through its node, when nodes are shown), circles sized by file size, and circles you can drag into place or right-click to change their color, one at a time or a whole node at once. Each vault can have its own named text colors, and is backed up every day it changes, with the rest of your data (see Settings → Backups). Code blocks can go on a sticky note or run in the terminal, including Python and Lua. **Today's note** opens a note for the day, with a calendar beside it and that day's events, tasks and Gantt work. Tasks from the Planner can be added to a daily note, and checklist items in any note can be added to the Planner; ticking one then ticks the other. The ? button lists the Markdown and shortcuts, with a search. Kept in `Documents\Vault` |
| **Planner** | Calendar with day and week views, events, tasks and time blocks. Gantt tasks and milestones appear on it too, with a toggle for each project, and clicking one opens it in the chart. **Daily note** beside a day opens that day's note in the Vault, and a task's menu can add it to today's |
| **Time Tracker** | Time yourself on what you're working on. Type what it is, then pick one of your projects (the one you're in to start with) or type anything else it's for, like Cleaning, and press **Start**. Names you've typed before are offered again; starting another timer stops the one running. The running timer shows in the title bar in every tool, with a button to stop it. Below, what you've timed is listed a day at a time, with each day's total and how it split between your projects and the other things you typed, as a bar and a total for each. **Week** shows a week at a time, from Monday: a bar for each day split by what the time went to, and a grid of each project's time on each day with totals for every row, every day and the week. Go back and forth a week at a time, with **This week** to come back. Click an entry to rename it or change what it's for, ▶ times the same thing again, and a deleted entry can be put back with **Undo**. Pick a **focus time** (15 to 90 minutes) to be told when it's up. If the computer sits idle while a timer runs (10 minutes to start with, set in Settings → Time Tracker), you're asked when you come back whether to keep that time or leave it out. **Export to Excel…** saves everything you've timed as an Excel workbook: every entry, each day's time for each project with the day's total, and each project's time in all. Opened from a project's **Time** tile, it shows only that project's time, with everyone's on a shared project: each day and week splits by who timed it, other people's entries show who made them and can't be changed (▶ still times the same thing for you), and the export covers just that project, with each person's time; ✕ goes back to all of your own. While signed in to a [team server](#team-server-in-progress), your time syncs between your own computers, and time on a shared project goes to everyone in it. **Start a timer** and **Stop the timer** are in the command palette too |
| **Sticky Notes** | Arrange small, medium or large notes on a board, or drag them off it to float on top of anything on your screen. Drop a note on another to stack them, on the board or floating, then flip through, take one out or spread the stack out; notes taken out stay tied to their stack, and **Stack again** puts it back together. A whole stack can be dragged off the board to float too. A note holds what fits on it; when one is full, **New note →** carries on writing on a new note on top of it. Start a line with `- [ ]` to make a checklist: Enter adds the next item, and clicking a box ticks it off. Wrap code in ``` to highlight it, and send command blocks, even multi-line scripts, to a new terminal tab. Link to a Vault note with `[[Note name]]`, and link back from the Vault the same way |
| **Gantt Chart** | Create projects and lay out their tasks on a timeline, with subtasks (which can have subtasks of their own), dependencies between tasks and milestones. Deleting a task also deletes its subtasks, and asks first saying how many |
| **Snippets** | Keep the bits of code you use again and again. Give each one a title and a language for its colors, find them with the search box, and copy one with a click. Start a word with # to search only the tags, like `#bash` or `#start-script`; the tags show up as you type, to pick with Enter, Tab or a click. Tag them, like Query, Start script or Sorting: pick a tag you've used before or type a new one, then click tags above the list to see only the snippets that have them. The five you use most are there, and **All tags** lists every one, to find and sort by name or by how often they're used. **New** (or Ctrl+N) adds one. Bash, PowerShell, Command Prompt, Python, Lua, JavaScript and TypeScript snippets can be run in a new terminal tab with **Run**, or typed in for you to press Enter with **Type in terminal**. Python, Lua, JavaScript and TypeScript are saved as a temporary script, and the terminal shows the command that runs it |
| **API Tester** | Send HTTP requests to any server, including ones that don't allow requests from web pages (CORS), and save them in collections. Write variables like `{{baseUrl}}` and `{{token}}` in the address, parameters, headers or body, give them a value for each environment (Local and Staging to start with), and switch between those with the list at the top |
| **SQL** | Connect to a running Postgres database, such as one in Docker. Browse and edit tables, or run queries. **History** lists the queries you've run on each connection, with when, how long they took and whether they failed. Click one to open it, or run it again from there. Star the ones you want to keep as favorites, and give them names |
| **Docker** | Run databases in Docker without typing commands: Postgres, MySQL, MariaDB, MongoDB and Redis. **New database** fills in a name, free port and password for you, downloads what's needed and starts it, reachable from this computer only. See which are running, start, stop and restart them, read their logs (or open them in the Log Viewer, in Dev Utilities), copy their connection details or URL, open their own command line in the terminal, or open a Postgres one in the SQL tool with one click. Deleting one keeps its data unless you choose to delete that too. Databases from Docker Compose and your other containers show up as well, and Docker itself can be started and stopped from here. Needs [Docker Desktop](#docker-desktop-optional) |
| **Git** | See what's changed in a repository, with diffs. **History** draws the commits of all branches, or only the one you're on, as a graph with its branches, merges and tags; click a commit to see its message and what it changed in each file. Click the branch's name at the top to find and switch to another one, including those that are only on the remote, or to make a new one. You can also right-click a commit to start a branch there. When switching would overwrite changes you haven't committed, they can be set aside, with a button to bring them back once you're on that branch again. Files open in the Editor are read again after a switch |
| **System Monitor** | Live CPU, memory, disk, network, process and GPU stats. **Ports** lists what's listening on which port: the program, the folder it was started in, and whether only this computer or your whole network can reach it. Type a number to see what's using that port, and click **Kill** to free it. Ports of Docker containers show the container's name, and stop only that container. **Storage** on a drive shows what its space is going to, like a phone does: photos, videos, music, documents, games, apps, developer files and more, with the biggest folders and files in each |
| **Dev Utilities** | JSON, Base64/URL, JWT, UUID, hash, timestamp, regex, text diff and color tools, and the **Log Viewer**. Read log files of any size, a Docker container's logs, or text you paste (Ctrl+V anywhere in the tool). Errors, warnings and the other levels are colored, as are the times at the start of lines, and the lines of a stack trace take the color of the error above them. Click a level above the log to see only those lines, and search with the box (Ctrl+F), by text or regular expression, going from one match to the next with Enter, or showing only the lines that match. Paths in the log can be clicked: a file opens in the Editor, at the line the log names (like `src/app.ts:42:7` or `File "main.py", line 12`), and a folder in the File Manager; right-click one to show it in its folder or copy it. Relative paths are looked for next to the log and in the project's main folder. Links open in the browser. **Follow** keeps the newest lines on screen as a file or container writes more; scroll up to stop, and a button shows how many new lines came in. Logs that were open are opened again with the app. Log files can be linked to a project, so they're listed first when opening one |

Press **Ctrl+K** anywhere to open the command palette and type what you want to do, so you can work without the mouse. It finds tools, settings, themes, Vault notes and commands for the tool you're in, and from any tool it can also:

- **Switch project**, change the one you're in, or start a new one.
- **Open a project**, then show its folder, link it to your project or start one with it, find a file in it, or open it in a terminal, Git or another app. Projects are the Git repositories in your user folder and beside the folders you have open.
- **Open a file** by its name, or type a full path to go right to it.
- **Start, stop or restart a container**, such as with "start postgres", see its logs, or open a Postgres one in the SQL tool.
- **Add a sticky note, task, event, note or API request**, complete a task, or start and stop a timer.
- **Run a saved command, switch Git branches, connect to a database, switch API environments or free a port**.

Commands that end in … ask for something next. **Enter** picks, and **Esc** goes back a step or closes the palette.

Press **Ctrl+Alt+S** in any tool to take a screenshot of it. It's saved in the Vault and added to the end of the last note you had open (or to a Screenshots note). To move a picture to a different note, point at it in the Vault and click **Move to note…**.

Click any picture in the Vault to see it large: scroll to zoom, drag to move around, double-click to zoom in on a spot or back out, and press **Esc** to close it. To change or delete a picture, point at it and click **Edit**.

To reorder the tools in the bar on the left, hold a tool's button and drag it up or down, or press **Alt+Up** / **Alt+Down** on the one that has focus.

Fonts, note sizes and most other behavior can be changed in **Settings**, where you can also build your own themes from your color palette.

## Projects

A project ties together what you work on for one thing, without moving any of it: it's a name, saved in the app, with links to folders, Gantt charts, Vault nodes, snippets, database connections, Docker containers and log files, which all stay where they are. Start one with **New project…** in the project menu at the top right, or in the command palette's **Switch project**, and link what belongs to it in the window that opens. Link any number of folders, or none; one is the main folder.

While you're in a project:

- **Folders:** new terminal tabs open in the main folder, the File Manager goes to it and new file tabs open in it, the Editor's Open and Save boxes start in it, and Git looks at its repository.
- **Gantt Chart:** the project's chart opens, and its charts come first in the list.
- **Vault:** its nodes are listed above the others, and its main node is picked, so new notes go there.
- **Snippets, SQL and Docker:** its snippets, connections and containers come first, under the project's name.
- **Log Viewer:** its log files are listed first when opening a log.
- **New things are linked:** a snippet, Gantt chart, connection or database made while you're in a project is that project's.

Nothing is hidden, so everything else is still a click away. Add something to the project you're in, or take it out, with the link button on a Gantt chart or container, **+ Project** on a connection, the **+** button with the project's name on a snippet, **+ Project** at the bottom of a log file in the Log Viewer (in Dev Utilities), or **Add to** when right-clicking a Vault node. **Leave** the project to have the app work as it does without one, with Git back on what it was looking at before.

The **Project** page, at the top of the side bar (or **Everything in** the project in the project menu), shows what the project links to as tiles: its folder's files, a small Gantt chart, its Vault notes, its snippets, whether its databases can be reached, whether its containers are running, its log files, and the time spent on it. Click anything to open it in its tool, and use **+ Link…** at the bottom of a tile to add more. **Customize** lets you drag the tiles around the grid, resize them from their corner, change their colors (including to ones from your own palettes) and hide them, and **?** explains the rest.

The ✎ beside a project in the menu opens its window again: rename it, link and unlink things, pick the main folder, or delete the project. Deleting one only removes the project and its links. A Vault node that's renamed or moved stays linked, and anything that's deleted is unlinked. A folder opened with **Open project** in the palette can also be linked to the project you're in, or start a new one.

A linked folder that isn't on this computer is marked **Not on this computer** in the project's window, on its page and in its Folder tile, and nothing starts in it. **Choose where it is…** points the link at a folder on this computer only. That matters once projects sync with a [team server](#team-server-in-progress), when a folder is in `D:\code` on one computer and in your user folder on another. The window then shows the link as **Here only**, with the path the other computers use, and **Use the shared path** goes back to that.

## Requirements

### FFmpeg

FFmpeg is used for video thumbnails and previews, for playing video formats other than MP4, WebM and Ogg, for playing Apple Lossless M4A files, and for the sound and video editors. Everything else works without it.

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

### Python, Lua and Node.js (optional)

Python and Lua code blocks in the Vault and on sticky notes, and Python, Lua, JavaScript and TypeScript snippets, need the language installed to run. Nothing else uses them.

```powershell
winget install Python.Python.3.12
```

JavaScript runs with Node.js, or else Bun or Deno. TypeScript runs with Bun or tsx, or with Node.js 23.6 or later.

```powershell
winget install OpenJS.NodeJS.LTS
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

Or create a release build, which is written to `target/release/bundle` (the app, the team server and the code they share are one Cargo workspace, so its build output is at the repository root):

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
server/         toolkit-server, the team server, with its Dockerfile and docker-compose.yml
crates/
  toolkit-sync/ Code shared by the app and the server: API messages, roles, and the sync
                change format and conflict rules
docs/           Plans for bigger features, like the team server
```

## Team server (in progress)

`toolkit-server` is a separate program that will let you sync your data between your own computers and share projects with a few friends. The app never needs it in order to work. The plan is in [docs/team-server-plan.md](docs/team-server-plan.md).

So far it has accounts and sign-in, and syncs **Projects**, the **saved commands** beside the terminal, **snippets**, **Gantt charts** (with their tasks, subtasks, dependencies and milestones) the **Planner** (events, tasks, task lists and time blocks) and the **Time Tracker** between your own computers. A project can be shared from the app, with its Gantt charts, saved commands, snippets and the time spent on it, invite codes (which the server can email), roles, leaving and stopping sharing. Tasks, saved commands and projects have a history, with **Put back**, and the notes of a Vault node linked to a project sync too, merging two people's edits. It runs in Docker with Postgres, and needs [Docker Desktop](https://www.docker.com/products/docker-desktop/):

```powershell
docker compose -f server/docker-compose.yml up -d --build
```

It listens on port 8787. The first time it starts it has no accounts, and prints a one-time setup code in its log:

```powershell
docker compose -f server/docker-compose.yml logs server
```

In the app, open **Settings → Team Server**, type the server's address (`localhost` on the same computer, or its Tailscale name or address from another one; port 8787 is added when you leave it out) and choose **Connect**. A new server asks for that setup code and makes your account its admin. After that, the same place signs in and out.

The app keeps the sign-in in Windows Credential Manager, never in a file or the web page's storage. A dot in the title bar shows how it's going: green when synced, blue and "Syncing…" while changes are being sent, grey when the server can't be reached (everything keeps working, and changes wait to be sent), and amber for a problem. Its tooltip says when it last synced and how many changes are waiting. Clicking it opens Settings → Team Server, which has **Sync now**. If a change from the server can't be saved on this computer, like a row this version of the app doesn't understand, the rest still syncs: that change is held and tried again with each sync, and Settings and the dot's tooltip say how many are held.

While signed in, the app syncs in the background (`src-tauri/src/team_sync.rs`): changes made here go to the server a few seconds after you make them, and changes from your other computers, or other people in a shared project, come in a moment after they're sent. The app keeps a live connection to the server (`src-tauri/src/team_live.rs`), and the server says over it when a project has something new; if that connection is down, as with an older server, changes come in every 30 seconds and whenever the window comes back into focus. When the same thing was changed on two computers, the later edit wins, field by field; a saved command counts as one field, so the later edit to it wins as a whole. The Planner syncs only between your own computers, never with a shared project; its reminders show on each computer that has the app open. Time Tracker entries sync between your own computers too, except time on a shared project, which goes to the project so everyone in it sees it; each entry says who timed it, and only they can change it. A viewer of a shared project can see its time but can't time it. Of `toolkit.db`, the saved commands and snippets sync: API collections and environments, SQL connections and query history stay on the computer. Sticky notes sync only between your own computers: what a note says, its color, size and stacks go along, while where it sits on the board, whether it floats in a window of its own and where, and "always on top" stay with each computer, so moving a note around sends nothing. A note from another computer lands on the board. A snippet syncs as a whole, so when it's edited on two computers before either syncs, the later edit wins. A linked folder's path syncs as it is; on a computer where that folder doesn't exist, the project marks it **Not on this computer**, and **Choose where it is…** points it somewhere else on that computer only (see [Projects](#projects)).

**Sharing a project.** In the project's window (**Rename or change folders…** on its page), **Share on the team server…** puts the project on the server with you as its owner. It, its links and the Gantt charts linked to it then sync with that shared project instead of your personal space, and a Gantt chart linked to it later joins it too; one that's unlinked stays shared. Snippets linked to it go along the same way, so everyone in it has them, and their edits come back. Its other links go along as links: the folders, notes and the rest stay on each computer, and a folder that isn't on someone's computer shows as **Not on this computer**. The page shows **Shared** next to the project's name, with a green dot and how many are online when others in it have the app open (the tooltip says who). In the project's window, each person in it has a dot: green while their app is open, and otherwise a tooltip saying when they were last seen. Someone counts as online while their app has used the server in the last two minutes; the app syncs at least every 30 seconds while it's open. When a shared project is no longer yours to sync, because you left it, were removed or it was deleted, it and its Gantt charts are removed from the computer; nothing is deleted anywhere else. Renaming a shared project renames it on the server too.

**Inviting people.** The same **Sharing** part of the project's window lists who's in it and their roles. An owner picks a role (editor or viewer) and chooses **Make an invite code**, then sends the code to the friend with the server's address. When the server has mail settings (see [Email invites](#email-invites)), there's a box for their email too: **Email an invite** sends them the code, the server's address and how to join, and still shows the code, in case the email doesn't arrive. The code is shown only then; the codes not used yet are listed with **Cancel**, and an emailed one also has **Send again**, which emails a new code that works for another 7 days (the old one stops working). An emailed invite that ran out stays listed for 30 days, so it can be sent again. Owners change people's roles with the menu next to their names and remove them with ×. **Leave…** takes you out of the project, and **Stop sharing…** (owners) deletes it from the server and from everyone else's computers, while you keep it, with its Gantt charts and what the others added, in your own space.

**Joining.** A friend with a code opens **Settings → Team Server**. Signed in, they type it under **Join a shared project**, choose **Check** to see what it's for, then **Join**. Without an account on that server, they type its address, choose **I have an invite code and no account here**, and pick a name and password; **Make account and join** does both. The project then comes down with the next sync. A viewer can look and run its saved commands. The server refuses changes from a viewer, so if they change the project on their computer anyway, the next sync puts it back the way the server has it (what they added is removed) and a notice says how many changes went back. A chart or command a viewer links to the project stays in their own space.

**Moving a project to another server.** While signed in to the old server, an owner chooses **Export…** in the project's window and saves it as a file: the project, its links, Gantt charts and saved commands, each row as the server has it, and who was in it. Then, signed in to the new server, **Settings → Team Server → Import a project…** puts it there with you as its owner. The rows keep their versions, so computers that had it carry on from where they were. People can't move with it, because accounts belong to a server: the app says who was in it and with which role, so you can invite them again. When they join, their copies of it on their computers join the project there, even if they synced with the new server first. A project with the same ID that's already on the server isn't imported over; delete it there first.

**Shared saved commands.** A saved command joins a project from its right-click menu beside the terminal (**Add to** the project), from the project's window (**Saved commands**), or by being made while you're in the project. It's then listed first, under **In** the project, and in a shared project it's shared with everyone in it, like a Gantt chart; one that's taken out again stays shared. A shared command runs on each person's own computer, so the app asks before running one whose text someone else wrote or changed: it shows the command, which project it's in and who changed it last, and starts on **Cancel**. Once you've run it, it isn't asked about again until its text changes. Commands you write or change yourself, and those in your personal space, never ask. Viewers can run a project's commands too, with the same check.

**Shared Vault notes.** A Vault node linked to a project (**Add to** when right-clicking it) syncs with that project: every note in it, subfolders included, goes to everyone in a shared project, or to your other computers when the project is your own. The notes stay ordinary Markdown files in each person's vault. A note in a shared node is sent as soon as it's saved (the editor saves 0.6 seconds after you stop typing), and the live connection brings it to the others' computers a moment later, so two people editing it see each other's work within a second or two. At the top of a note, "Sam has this note open too" says when someone else has it open in a tab, so you know before you both start on the same lines. Without the live connection, while a note in a shared node is open the app fetches changes every 5 seconds instead of every 30, and nobody's open notes are shown. When two people change the same note, their edits are merged line by line; only when both changed the same lines is the other version saved beside it as `Note (conflict from Sam).md`, so nothing is lost. Typing that hasn't been saved yet is merged too. A note deleted by someone else goes to your Recycle Bin, unless you changed it meanwhile, in which case it comes back for everyone. Each computer keeps a node's notes where they are: renaming the node on one computer doesn't move it on the others, and a node that arrives where you already have a folder of the same name with other notes in it goes beside it as `Name (synced)`, so your own notes never mix with theirs. If a node's folder goes missing, as when it's renamed outside the app, nothing is deleted anywhere: its notes wait until it's back. A viewer's edits stay in their own files and aren't sent. Leaving a project, or unlinking the node, leaves the notes on your computer. Only `.md` notes up to 1 MB sync.

**Pictures don't sync, on purpose.** The team server never holds pictures, so nobody who runs one has to look after them. To put a picture in a shared note, keep it somewhere everyone can open, like a shared drive or a picture host, and paste its link: a link to a picture (an address ending in `.png`, `.jpg` and the like) turns into `![](link)` and shows as the picture. Pasting or dropping a picture file into a note in a shared node asks first, and **Keep it just for me** saves it on your computer only. A picture that isn't on your computer shows a note saying so instead. A note with a picture written into its text (`data:image/...`) doesn't sync until it's taken out, and the app says which note; the server refuses such notes too. Showing a picture from a link loads it from that site, which sees that the note was opened.

**History and putting things back.** While signed in, a Gantt task's window, a saved command's right-click menu and a project's window have **History**. It lists the changes the server has for that one thing, newest first: who made each, when, and what it changed (click one for the old and new values). A change that lost a conflict is listed too, dashed, with the value that lost, so nothing is lost silently. **Put back** on an older change makes it as it was then. That's an ordinary edit made on your computer, so it syncs to everyone and stays in the history; a put-back saved command still asks before running on each computer where its text wasn't approved. A task's chart stays as it is, and a parent task that has since been deleted isn't brought back. Viewers can look at the history but not put things back. History starts when the row reached the space it's in now, so a project's history starts when it was shared.

**Tasks assigned to you.** In a Gantt chart that's in a shared project, a task's **Assigned To** suggests the usernames of the people in it. When someone else sets a task's **Assigned To** to your username (any case, with or without an @), the next sync tells you: a notice in the app, with **Open** to go to the chart with the task selected, and a Windows notification. **Settings → Team Server** can turn the Windows notification off. Nothing is said for tasks you assigned to yourself, for one that was yours already, or for what was assigned before this computer first synced the project.

The database password defaults to `dev-toolbox`, which is fine for trying it out. To change it, copy `server/.env.example` to `server/.env` and edit it before the first start.

| Endpoint | What it does |
|---|---|
| `GET /health` | Whether the server and its database are up, whether it still needs its admin, and whether it can send email |
| `POST /api/setup` | Makes the first account, the admin, with the setup code |
| `POST /api/auth/login` | Signs in and returns a token |
| `POST /api/auth/logout` | Signs out the device the token belongs to |
| `GET /api/me` | The signed-in account |
| `POST /api/sync/push` | Sends changes to a project's rows; answers with the server's copy of each row and anything that lost a conflict |
| `GET /api/sync/pull` | The rows of a project changed since the last pull (`?project_id=...&after=N`) |
| `GET /api/live` | A WebSocket that says when a project you're in has changes to pull, and who has which shared notes open |
| `GET /api/sync/history` | One row's changes, newest first, with what it looked like after each (`?project_id=...&kind=gantt_tasks&id=...`) |
| `GET /api/projects` | The shared projects you're in, with your role in each and who else is online |
| `POST /api/projects` | Shares a project: puts it on the server with you as its owner |
| `DELETE /api/projects/{id}` | Deletes a shared project from the server, for owners |
| `GET /api/projects/{id}/export` | Everything in a shared project, with who was in it, to import onto another server, for owners |
| `POST /api/projects/import` | Puts an exported project on this server with you as its owner (up to 64 MB) |
| `GET /api/projects/{id}/invites` | Its invite codes that can still be used, for owners |
| `POST /api/projects/{id}/invites` | Makes an invite code that makes someone an editor or a viewer, and emails it if given an address, for owners |
| `DELETE /api/projects/{id}/invites/{invite_id}` | Cancels an invite code, for owners |
| `POST /api/projects/{id}/invites/{invite_id}/resend` | Emails an invite again with a new code, for owners |
| `POST /api/admin/test-email` | Sends a test email with the server's mail settings, for the admin |
| `GET /api/projects/{id}/members` | Who's in the project, with their roles, when each was last seen and whether they're online |
| `PUT /api/projects/{id}/members/{user_id}` | Gives someone another role, for owners |
| `DELETE /api/projects/{id}/members/{user_id}` | Removes someone, for owners, or leaves the project with your own ID |
| `POST /api/invites/check` | What an invite code is for, without using it or signing in |
| `POST /api/invites/accept` | Joins a project with an invite code |
| `POST /api/invites/signup` | Makes an account with an invite code and joins its project |

Signed-in requests send `Authorization: Bearer <token>`. A token stops working after 90 days without use. Passwords are stored as Argon2id hashes, tokens as SHA-256 hashes, and 10 wrong passwords for one username block it for 15 minutes. At most one password check per CPU core runs at a time, so a burst of sign-ins can't use up the server's memory.

An invite code, such as `K7QF-M2XP-9RTD`, works once, within 7 days, and is shown only when it's made: the server keeps a hash of it. It goes in a request's body, never in its address, so it doesn't end up in logs. Typed in any case, with or without the dashes, it still works. Roles are checked by the server on every request: owners invite and remove people and change roles, editors change the project's data, and viewers can only look (and run saved commands). A project always keeps at least one owner, and your personal space can't be shared.

**Behind a web proxy.** Over Tailscale or your own network, nothing needs setting up. If you put the server behind a web proxy such as nginx or Caddy, the proxy has to pass WebSockets through for `/api/live`: Caddy does by itself, and nginx needs `proxy_http_version 1.1;`, `proxy_set_header Upgrade $http_upgrade;` and `proxy_set_header Connection "upgrade";`. Without that, syncing still works, only less quickly.

### Email invites

The server can email invite codes, through a mail account you already have; it doesn't run a mail server of its own. It's optional: without mail settings, invites are codes you send yourself. Copy `server/.env.example` to `server/.env` if you haven't, fill in the `SMTP_` lines, and restart the server (`docker compose -f server/docker-compose.yml up -d`). Its log says `Email: invites are sent through ...` when the settings are read, and stops with a message saying what's wrong when they don't add up.

| Setting | What it is |
|---|---|
| `SMTP_HOST` | The mail server, such as `smtp.gmail.com`. Leave it empty to send no email |
| `SMTP_SECURITY` | `starttls` (the default, port 587), `tls` (port 465), or `none` (only for a mail server on your own network) |
| `SMTP_PORT` | Only when it isn't the usual one for `SMTP_SECURITY` |
| `SMTP_USERNAME`, `SMTP_PASSWORD` | The mail account's sign-in |
| `SMTP_FROM` | Who emails are from, such as `Dev Toolkit <you@gmail.com>`. Defaults to `SMTP_USERNAME` |
| `PUBLIC_URL` | The address friends reach the server at, such as `http://my-server.example:8787`. Without it, an email gives the address the inviter's app uses, which is right unless that's `localhost` |

For Gmail, turn on 2-Step Verification for the account, make an app password at [myaccount.google.com/apppasswords](https://myaccount.google.com/apppasswords), and use it as `SMTP_PASSWORD`, not the account's own password. Services such as Resend or Mailgun give an SMTP host, username and password to put in the same way.

The admin can check the settings with **Send a test email** in **Settings → Team Server**. One account can send at most 20 emails an hour, so a stolen sign-in can't turn your mail account into a spam sender. An email that the mail server turns away isn't counted, and its invite isn't kept.

### Backups

The compose file's `backup` service backs the database up once a day into `server/backups`, and deletes backups older than 30 days (never the newest). It checks every hour whether a backup is due, so a computer that was off at the usual time still gets one when it's back on. To keep them on another drive, set `BACKUP_DIR` in `server/.env`, such as `BACKUP_DIR=D:/Backups/toolkit-server`; `BACKUP_EVERY_HOURS` and `BACKUP_KEEP_DAYS` change how often and how long.

Back up now, or list the backups:

```powershell
docker compose -f server/docker-compose.yml exec backup sh /scripts/backup.sh now
```

```powershell
docker compose -f server/docker-compose.yml exec backup sh /scripts/backup.sh list
```

To put one back, stop the server, restore, then start it again. The restore first backs up the database as it is, so it can be undone the same way:

```powershell
docker compose -f server/docker-compose.yml stop server
```

```powershell
docker compose -f server/docker-compose.yml exec backup sh /scripts/backup.sh restore toolkit-2026-12-15-030000.dump
```

```powershell
docker compose -f server/docker-compose.yml start server
```

The server's tests run with:

```powershell
cargo test -p toolkit-server -p toolkit-sync
```

The sync tests need a Postgres to write to, and are skipped without one. To run them too, start a throwaway database (it's removed when stopped), point `TEST_DATABASE_URL` at it, and run the tests again:

```powershell
docker run -d --rm --name toolkit-test-db -p 127.0.0.1:55433:5432 -e POSTGRES_USER=toolkit -e POSTGRES_PASSWORD=dev-toolbox -e POSTGRES_DB=toolkit_test postgres:17
```

```powershell
$env:TEST_DATABASE_URL = "postgres://toolkit:dev-toolbox@127.0.0.1:55433/toolkit_test"; cargo test -p toolkit-server
```

```powershell
docker stop toolkit-test-db
```

The app's sync has two kinds of tests. Two pretend computers syncing through a pretend server run with the app's other tests (`cargo test -p dev-toolkit --lib sync_store`). The same through the real server in Docker is skipped unless it's told where the server is and which account to use; each test adds a project to that account and deletes it again. They share the account, so they run one at a time:

```powershell
$env:TEAM_SERVER_URL = "http://localhost:8787"; $env:TEAM_SERVER_USER = "test"; $env:TEAM_SERVER_PASSWORD = "dev-toolbox"; cargo test -p dev-toolkit --lib team_sync -- --test-threads=1
```

## Data storage

App data is stored in SQLite databases under:

```text
%APPDATA%\com.dcarl.dev-toolkit\
```

- `toolkit.db` holds saved commands, snippets, API collections and environments, SQL connections and their query history.
- `planner.db`, `gantt.db`, `sticky_notes.db` and `projects.db` hold the Planner (and the Time Tracker's entries), Gantt charts, sticky notes and Projects.

Lists that older versions kept in the page's own storage are moved into `toolkit.db` the first time a new version runs. The old copy is left where it was, unused. Settings, the theme, layouts and other things that belong to one computer stay in the page's storage. Saved passwords are kept in Windows Credential Manager.

**Settings → Backups** looks after all of it, Vault notes included. Each part (Vault notes, Gantt charts, Planner, saved lists, Projects, sticky notes and settings) has its own schedule: every day, every week or off. A part is only backed up when it has changed since its last backup. Each run makes one zip, `Backup <date>.zip`, in `Documents\Dev Toolkit Backups` (the folder can be changed). Backups older than 30 days are deleted, but the newest backup of each part is always kept, and backups you saved yourself are never touched. Old Vault backups in `Documents\Vault Backups` are left where they are.

**Save a backup…** saves the parts you tick into a zip wherever you like. **Restore from a backup…** shows what a backup holds and puts back only the parts you tick; putting back Vault notes makes the Vault exactly as it was in the backup. Before putting anything back, the app saves how those parts were in `Backups before restoring` in the folder above.

The databases also keep track of what changed and what was deleted, ready for syncing between computers later. See [docs/team-server-plan.md](docs/team-server-plan.md).

## Roadmap

- Continued feature development toward a 1.0 release
- After 1.0, active development will move to feature branches, with the main branch reserved for stable releases

## License

MIT

File and folder icons are from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) (MIT).

PDFs are shown with [PDF.js](https://mozilla.github.io/pdf.js/) (Apache-2.0).
