# Dev Toolkit

An all-in-one desktop app for everyday development work, with a terminal, file manager, editor, planner and more in a single window. Built with [Tauri 2](https://tauri.app), [Svelte 5](https://svelte.dev) and Rust.

> **Note:** This project is under active development and will change often until 1.0. It is built and tested on Windows.

## Features

| Tool | What it does |
| --- | --- |
| **Terminal** | Tabbed terminal with PowerShell, Command Prompt and Git Bash |
| **File Manager** | Browse files in grid, list or details view, with search, thumbnails, Git status and a folder tree with file type icons and guide lines |
| **Editor** | Tabbed text editor with syntax highlighting and a command palette |
| **Media Viewer** | View images and play videos |
| **Vault** | Linked notes in plain Markdown that render as you type, organized into folders called nodes, with colored text, clickable task lists, tables, pictures you can paste in, and tags. Link with `[[Note name]]` or to files and folders on your computer. Work in tabs and two side-by-side panes, with an outline, backlinks and tags on the side, and a top-down graph of how your notes link together. The ? button lists the Markdown and shortcuts. Kept in `Documents\Vault` |
| **Planner** | Calendar with day and week views, events, tasks and time blocks |
| **Sticky Notes** | Arrange small, medium or large notes on a board, or drag them off it to float on top of anything on your screen. Wrap code in ``` to highlight it, and send command blocks, even multi-line scripts, to a new terminal tab |
| **Gantt Chart** | Create projects and lay out their tasks on a timeline |
| **API Tester** | Send HTTP requests and save them in collections |
| **SQL** | Connect to a running Postgres database, such as one in Docker. Browse and edit tables, or run queries |
| **Git** | See repository status and diffs |
| **System Monitor** | Live CPU, memory, disk, network, process and GPU stats |
| **Dev Utilities** | JSON, Base64/URL, JWT, UUID, hash, timestamp, regex, text diff and color tools |

Fonts, note sizes and most other behavior can be changed in **Settings**.

## Requirements

### FFmpeg

**FFmpeg must be installed separately** because it is not bundled with the app. It is used for video thumbnails and previews, and for playing formats other than MP4, WebM and Ogg. Everything else works without it.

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

## License

MIT

File and folder icons are from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) (MIT).
