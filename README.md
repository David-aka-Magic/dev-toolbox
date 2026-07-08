# dev-toolkit

A multi-tool developer workspace desktop app for Windows, built with Tauri v2, SvelteKit, and TypeScript. dev-toolkit brings together the tools I reach for most often during day-to-day development into a single, fast, native window.

> **Status:** Active development (pre-1.0). Expect frequent changes as features are added and refined. Once 1.0 is reached, development will move to feature branches to keep `main` stable.

## Features

- **Terminal** — Integrated shell (xterm.js) for running commands without leaving the app
- **File Manager** — Browse, manage, and preview files, including video thumbnail/preview generation via FFmpeg
- **Editor** — Rich text/code editor with syntax highlighting
- **API Tester** — Send and inspect HTTP requests during development
- **Image Viewer** — Quick image preview and inspection
- **Planner** — Task planning backed by its own local database
- **Gantt Chart Maker** — Visual project timelines with parent/subtask bars and task dependencies, backed by its own local database

## Tech Stack

- **Frontend:** SvelteKit, TypeScript, Vite
- **Desktop shell:** Tauri v2
- **Backend:** Rust (`rusqlite` for SQLite persistence)
- **Runtime:** [Bun](https://bun.sh)
- **Platform:** Windows

## Prerequisites

Before running dev-toolkit, make sure you have the following installed:

### PowerShell
The Terminal tool relies on an up-to-date PowerShell. Install or update it via:
```powershell
winget install Microsoft.PowerShell
```

### FFmpeg
Required for video thumbnail and preview generation. dev-toolkit looks for `ffmpeg.exe` in one of the following locations:

- `C:\ffmpeg\ffmpeg.exe`
- `C:\ffmpeg\bin\ffmpeg.exe`
- `C:\Program Files\ffmpeg\bin\ffmpeg.exe`
- `C:\Program Files (x86)\ffmpeg\bin\ffmpeg.exe`

Download FFmpeg from [ffmpeg.org](https://ffmpeg.org/download.html) and place it in one of the paths above.

### Development toolchain
- [Bun](https://bun.sh) — JavaScript runtime and package manager
- [Rust](https://www.rust-lang.org/tools/install) — required by Tauri
- [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/) — WebView2, Visual Studio Build Tools, etc.

## Getting Started

Install dependencies:
```powershell
bun install
```

Run in development mode:
```powershell
bun run tauri dev
```

Build a production release:
```powershell
bun run tauri build
```

## Data Storage

App data (including SQLite databases for Planner and Gantt Chart Maker) is stored under:
```
%APPDATA%\com.dcarl.dev-toolkit\
```

## Roadmap

- Continued feature development toward a 1.0 release
- After 1.0, active development will move to feature branches, with `main` reserved for stable releases


## Known Bugs

-Letter spacing in terminal
-File manager right click not behaving properly
