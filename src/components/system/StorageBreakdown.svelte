<script lang="ts">
  import { fileTabs } from '$lib/stores/fileTabStore';
  import { currentView } from '$lib/stores/viewStore';
  import { cancelDriveScan, driveScans, ensureDrive, scanDrive } from '$lib/stores/storageScanStore';

  // What a drive's space goes to, like a phone's storage screen, shown below the drive.

  let { mount, popout = false }: {
    mount: string;
    /** In the pop-out window, which has no File Manager to open folders in. */
    popout?: boolean;
  } = $props();

  const CATEGORIES: Record<string, { label: string; color: string }> = {
    photos: { label: 'Photos', color: '#f59e0b' },
    videos: { label: 'Videos', color: '#ef4444' },
    music: { label: 'Music', color: '#ec4899' },
    documents: { label: 'Documents', color: '#3b82f6' },
    games: { label: 'Games', color: '#22c55e' },
    apps: { label: 'Apps', color: '#8b5cf6' },
    developer: { label: 'Developer', color: '#14b8a6' },
    recycle: { label: 'Recycle Bin', color: '#a3a3a3' },
    other: { label: 'Other', color: '#64748b' },
    system: { label: 'System', color: '#cbd5e1' },
  };

  $effect(() => ensureDrive(mount));

  const drive = $derived($driveScans[mount]);
  const report = $derived(drive?.report ?? null);
  let expanded = $state<string | null>(null);

  /** Largest first. The system is what's left of the used space, and goes in by its size too. */
  const rows = $derived.by(() => {
    if (!report) return [];
    return [
      ...report.categories.map((c) => ({ ...c, top_files: c.top_files ?? [] })),
      { id: 'system', bytes: report.system, files: 0, top: [], top_files: [] },
    ]
      .filter((row) => row.bytes > 0)
      .sort((a, b) => b.bytes - a.bytes);
  });

  const overcounted = $derived(report?.overcounted ?? 0);

  function bytes(n: number): string {
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let value = n;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit++;
    }
    return `${value.toFixed(unit >= 3 ? 1 : 0)} ${units[unit]}`;
  }

  const share = (n: number) => (report && report.total ? (n / report.total) * 100 : 0);

  const when = (time: number) =>
    new Date(time).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });

  function openFolder(path: string) {
    fileTabs.updateActivePath(path);
    currentView.set('files');
  }

  /** The folder a file is in. */
  const parentOf = (path: string) => path.replace(/[\\/][^\\/]*$/, '') || path;

  /** Shorter to read: the drive is shown just above. */
  const shortPath = (path: string) => path.slice(mount.replace(/[\\/]+$/, '').length).replace(/^[\\/]+/, '') || path;
</script>

<div class="storage">
  {#if drive?.scanId}
    <div class="scanning">
      <div class="spinner" aria-hidden="true"></div>
      <span>Scanning… <span class="muted">{drive.progress.files.toLocaleString()} files, {bytes(drive.progress.bytes)} so far</span></span>
      <button class="btn" onclick={() => cancelDriveScan(mount)}>Cancel</button>
    </div>
  {/if}

  {#if drive?.error}
    <p class="error">The scan didn't finish: {drive.error}</p>
  {/if}

  {#if report}
    <div class="stack" role="img" aria-label="How the space on {mount} is used">
      {#each rows as row (row.id)}
        <div class="segment" style:width="{share(row.bytes)}%" style:background={CATEGORIES[row.id].color} title="{CATEGORIES[row.id].label}: {bytes(row.bytes)}"></div>
      {/each}
    </div>

    <div class="list">
      {#each rows as row (row.id)}
        {@const info = CATEGORIES[row.id]}
        <button
          class="row"
          class:open={expanded === row.id}
          disabled={!row.top.length}
          onclick={() => (expanded = expanded === row.id ? null : row.id)}
          aria-expanded={row.top.length ? expanded === row.id : undefined}
          title={row.id === 'system'
            ? `What's left of the used space: Windows, the page file, restore points${report.unreadable ? ` and ${report.unreadable.toLocaleString()} folders that couldn't be read without administrator rights` : ''}`
            : `${row.files.toLocaleString()} files. Click for the biggest folders and files.`}
        >
          <span class="dot" style:background={info.color}></span>
          <span class="label">{info.label}</span>
          <span class="size">{bytes(row.bytes)}</span>
          <span class="muted pct">{share(row.bytes).toFixed(1)}%</span>
        </button>
        {#if expanded === row.id}
          <div class="folders">
            {#if row.top_files.length}<span class="heading">Biggest folders</span>{/if}
            {#each row.top as folder (folder.path)}
              {#if popout}
                <div class="folder" title={folder.path}>
                  <span class="path">{shortPath(folder.path)}</span>
                  <span class="mono">{bytes(folder.bytes)}</span>
                </div>
              {:else}
                <button class="folder" title="Open {folder.path} in the File Manager" onclick={() => openFolder(folder.path)}>
                  <span class="path">{shortPath(folder.path)}</span>
                  <span class="mono">{bytes(folder.bytes)}</span>
                </button>
              {/if}
            {/each}
            {#if row.top_files.length}
              <span class="heading">Biggest files</span>
              {#each row.top_files as file (file.path)}
                {#if popout}
                  <div class="folder" title={file.path}>
                    <span class="path">{shortPath(file.path)}</span>
                    <span class="mono">{bytes(file.bytes)}</span>
                  </div>
                {:else}
                  <button class="folder" title="Open the folder it's in, {parentOf(file.path)}, in the File Manager" onclick={() => openFolder(parentOf(file.path))}>
                    <span class="path">{shortPath(file.path)}</span>
                    <span class="mono">{bytes(file.bytes)}</span>
                  </button>
                {/if}
              {/each}
            {/if}
          </div>
        {/if}
      {/each}
    </div>

    {#if overcounted > 0}
      <p class="note">
        The files add up to {bytes(overcounted)} more than Windows says is used, so some space is counted twice
        (usually files deduplicated or linked by a backup or sync tool). How much the system takes can't be worked out.
        The biggest files under each type may show what it is.
      </p>
    {/if}

    <div class="footer">
      <span class="muted">Scanned {when(report.scannedAt)} · {report.files.toLocaleString()} files in {Math.round(report.seconds)}s</span>
      {#if !drive?.scanId}<button class="btn" onclick={() => scanDrive(mount)}>Scan again</button>{/if}
    </div>
  {:else if !drive?.scanId}
    <div class="intro">
      <span class="muted">See what's using the space: photos, videos, games, apps and more. Reading every file can take a minute or two, and Windows' own files are skipped.</span>
      <button class="btn" onclick={() => scanDrive(mount)}>Scan {mount}</button>
    </div>
  {/if}
</div>

<style>
  .storage {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 4px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-main);
    font-size: 12px;
  }

  .btn {
    flex: none;
    padding: 2px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-panel);
    color: var(--text-main);
    font: inherit;
    font-size: 11px;
    cursor: pointer;
  }
  .btn:hover { border-color: var(--border-focus); }

  .muted { color: var(--text-muted); font-size: 11px; }
  .mono {
    flex: none;
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .error { margin: 0; color: #f85149; }

  .intro, .scanning, .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .scanning > span { flex: 1; }
  .spinner {
    flex: none;
    width: 12px;
    height: 12px;
    border: 2px solid var(--border);
    border-top-color: var(--border-focus);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }

  /* The empty part at the end is the free space. */
  .stack {
    display: flex;
    height: 10px;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 3px;
    background: var(--bg-panel);
  }
  .segment { flex: none; height: 100%; }

  .list { display: flex; flex-direction: column; }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 6px;
    border: none;
    border-radius: 3px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row:hover:not(:disabled), .row.open { background: var(--hover-bg); }
  .row:disabled { cursor: default; }
  .dot { flex: none; width: 9px; height: 9px; border-radius: 2px; }
  .label { flex: 1; min-width: 0; }
  .size { min-width: 64px; text-align: right; font-variant-numeric: tabular-nums; }
  .pct { min-width: 38px; text-align: right; }

  .folders { display: flex; flex-direction: column; margin: 0 0 4px 23px; }
  .heading {
    padding: 4px 6px 1px;
    color: var(--text-muted);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .note { margin: 0; color: var(--text-muted); font-size: 11px; line-height: 1.4; }
  .folder {
    display: flex;
    gap: 10px;
    justify-content: space-between;
    min-width: 0;
    padding: 2px 6px;
    border: none;
    border-radius: 3px;
    background: none;
    color: var(--text-muted);
    font: inherit;
    font-size: 11px;
    text-align: left;
  }
  button.folder { cursor: pointer; }
  button.folder:hover { background: var(--hover-bg); color: var(--text-main); }
  /* A long path keeps its end, which names the folder. */
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
</style>
