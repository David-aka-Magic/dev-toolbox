<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { getCurrentWebviewWindow, WebviewWindow } from '@tauri-apps/api/webviewWindow';
  import { untrack } from 'svelte';
  import PortsPanel from './PortsPanel.svelte';
  import Sparkline from './Sparkline.svelte';
  import StorageBreakdown from './StorageBreakdown.svelte';
  import { confirmAction } from '$lib/utils/confirmDialog';

  /**
   * `active`: only receive data while this is true (the main window keeps every
   * tool mounted, so the System tool passes "is it on screen").
   * `popout`: rendered in its own small window.
   */
  let { active = true, popout = false }: { active?: boolean; popout?: boolean } = $props();

  // ---- Types (match src-tauri/src/sysmon.rs) --------------------------------
  interface Cpu {
    name: string;
    physical_cores: number | null;
    logical_cores: number;
    usage: number;
    per_core: number[];
    freq_mhz: number;
  }
  interface Mem {
    total: number;
    used: number;
    swap_total: number;
    swap_used: number;
  }
  interface Disk {
    name: string;
    mount: string;
    total: number;
    available: number;
    kind: string;
    removable: boolean;
    read_bps: number;
    write_bps: number;
  }
  interface Net {
    rx_bps: number;
    tx_bps: number;
    interfaces: { name: string; rx_bps: number; tx_bps: number }[];
  }
  interface Gpu {
    id: string;
    name: string;
    source: 'nvidia' | 'windows';
    usage: number | null;
    temp_c: number | null;
    mem_used: number | null;
    mem_total: number | null;
    shared_used: number | null;
    power_w: number | null;
    power_limit_w: number | null;
    clock_mhz: number | null;
    mem_clock_mhz: number | null;
    fan_pct: number | null;
    top: { pid: number; name: string; usage: number; vram: number }[];
  }
  interface Proc {
    pid: number;
    name: string;
    cpu: number;
    mem: number;
    disk_bps: number;
    gpu: number;
    vram: number;
  }
  /** Processes with the same name added together ("brave.exe ×32"). */
  interface Group {
    name: string;
    count: number;
    pids: number[];
    cpu: number;
    mem: number;
    disk_bps: number;
    gpu: number;
    vram: number;
  }
  interface Sample {
    t: number;
    uptime_s: number;
    cpu: Cpu;
    memory: Mem;
    disks: Disk[];
    net: Net;
    gpus: Gpu[];
    processes: Proc[] | null;
  }

  const HISTORY = 60;
  const MAX_PROCESS_ROWS = 60;

  // $state.raw: samples are replaced, never edited, so skip deep reactivity.
  let history = $state.raw<Sample[]>([]);
  let processes = $state.raw<Proc[]>([]);
  let error = $state<string | null>(null);
  let latest = $derived(history.length ? history[history.length - 1] : null);

  // ---- Subscription -----------------------------------------------------------
  function push(s: Sample) {
    if (s.processes) processes = s.processes;
    const light = { ...s, processes: null };
    history = [...history.slice(-(HISTORY - 1)), light];
  }

  $effect(() => {
    if (!active) return;
    let stopped = false;
    let unlisten: (() => void) | null = null;
    const win = getCurrentWebviewWindow();

    (async () => {
      try {
        unlisten = await win.listen<Sample>('sysmon://sample', (e) => push(e.payload));
        if (stopped) {
          unlisten();
          return;
        }
        const past = await invoke<Sample[]>('sysmon_subscribe');
        if (stopped) return;
        // Merge what Rust remembered with anything that arrived in the meantime.
        const seen = new Set(history.map((h) => h.t));
        history = [...past.filter((p) => !seen.has(p.t)), ...history]
          .sort((a, b) => a.t - b.t)
          .slice(-HISTORY);
        error = null;
      } catch (e) {
        error = String(e);
      }
    })();

    return () => {
      stopped = true;
      unlisten?.();
      invoke('sysmon_unsubscribe').catch(() => {});
    };
  });

  // ---- Series for the graphs -------------------------------------------------
  let cpuSeries = $derived(history.map((h) => h.cpu.usage));
  let memSeries = $derived(history.map((h) => (h.memory.total ? (h.memory.used / h.memory.total) * 100 : 0)));
  let rxSeries = $derived(history.map((h) => h.net.rx_bps));
  let txSeries = $derived(history.map((h) => h.net.tx_bps));
  let netMax = $derived(Math.max(64 * 1024, ...rxSeries, ...txSeries));

  function gpuSeries(id: string) {
    return history.map((h) => h.gpus.find((g) => g.id === id)?.usage ?? 0);
  }

  // ---- Processes -------------------------------------------------------------
  type SortKey = 'name' | 'cpu' | 'mem' | 'gpu' | 'vram' | 'disk_bps';
  let sortKey = $state<SortKey>((localStorage.getItem('sysmon-sort') as SortKey) || 'cpu');
  let grouped = $state(localStorage.getItem('sysmon-grouped') === '1');
  let filter = $state('');
  // Start collapsed in the small pop-out window, open in the main window.
  let showProcesses = $state(untrack(() => !popout));

  $effect(() => {
    localStorage.setItem('sysmon-sort', sortKey);
    localStorage.setItem('sysmon-grouped', grouped ? '1' : '0');
  });

  /** Add up processes that share a name. */
  function groupByName(list: Proc[]): Group[] {
    const map = new Map<string, Group>();
    for (const p of list) {
      const key = p.name.toLowerCase();
      let g = map.get(key);
      if (!g) {
        g = { name: p.name, count: 0, pids: [], cpu: 0, mem: 0, disk_bps: 0, gpu: 0, vram: 0 };
        map.set(key, g);
      }
      g.count++;
      g.pids.push(p.pid);
      g.cpu += p.cpu;
      g.mem += p.mem;
      g.disk_bps += p.disk_bps;
      g.gpu = Math.min(100, g.gpu + p.gpu);
      g.vram += p.vram;
    }
    return [...map.values()];
  }

  const asGroup = (p: Proc): Group => ({ ...p, count: 1, pids: [p.pid] });

  function sortRows(rows: Group[], key: SortKey) {
    return [...rows].sort((a, b) => (key === 'name' ? a.name.localeCompare(b.name) : b[key] - a[key]));
  }

  let matching = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return q ? processes.filter((p) => p.name.toLowerCase().includes(q) || String(p.pid) === q) : processes;
  });
  let rowCount = $derived(grouped ? groupByName(matching).length : matching.length);
  let shownRows = $derived(
    sortRows(grouped ? groupByName(matching) : matching.map(asGroup), sortKey).slice(0, MAX_PROCESS_ROWS)
  );

  async function endTask(row: Group) {
    const message =
      row.count > 1
        ? `End all ${row.count} "${row.name}" processes?\n\nAnything unsaved in them will be lost.`
        : `End "${row.name}" (PID ${row.pids[0]})?\n\nAnything unsaved in it will be lost.`;
    if (!(await confirmAction(message, { title: 'End task', confirm: 'End task', danger: true }))) return;
    const failed: string[] = [];
    for (const pid of row.pids) {
      try {
        await invoke('sysmon_kill', { pid });
      } catch (e) {
        failed.push(`PID ${pid}: ${e}`);
      }
    }
    const gone = new Set(row.pids);
    processes = processes.filter((x) => !gone.has(x.pid));
    if (failed.length) alert(`Some processes couldn't be ended:\n\n${failed.join('\n')}`);
  }

  // ---- "Top users" pop-ups on the cards ---------------------------------------
  /** Which card the mouse is over; its pop-up lists the biggest users. */
  let hovered = $state<string | null>(null);
  const TOP_N = 6;

  function topBy(key: 'cpu' | 'mem' | 'disk_bps') {
    return sortRows(groupByName(processes), key)
      .filter((g) => g[key] > 0)
      .slice(0, TOP_N);
  }

  function gpuTop(gpu: Gpu) {
    // Group the card's users by name too (a browser runs several GPU processes).
    const rows = groupByName(gpu.top.map((t) => ({ ...t, cpu: 0, mem: 0, disk_bps: 0, gpu: t.usage })));
    return sortRows(rows, 'vram').slice(0, TOP_N);
  }

  // ---- Pop-up position: next to the cursor, kept on screen --------------------
  let mouse = $state({ x: 0, y: 0 });
  let popW = $state(0);
  let popH = $state(0);
  let winW = $state(0);
  let winH = $state(0);
  let popPos = $derived.by(() => {
    const gap = 14;
    let x = mouse.x + gap;
    let y = mouse.y + gap;
    if (x + popW > winW - 4) x = Math.max(4, mouse.x - gap - popW);
    if (y + popH > winH - 4) y = Math.max(4, mouse.y - gap - popH);
    return { x, y };
  });

  // ---- Tile layout: which cards show, and in what order -------------------------
  // The main window and the pop-out each keep their own layout.
  interface Tile {
    id: string;
    label: string;
    gpu?: Gpu;
  }
  interface Layout {
    order: string[];
    hidden: string[];
  }
  const LAYOUT_KEY = untrack(() => popout) ? 'sysmon-layout-popout' : 'sysmon-layout';

  function loadLayout(): Layout {
    try {
      const l = JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? '');
      if (Array.isArray(l?.order) && Array.isArray(l?.hidden)) return l;
    } catch {
      // Nothing saved yet, or it's unreadable: use the default.
    }
    return { order: [], hidden: [] };
  }

  let layout = $state.raw<Layout>(loadLayout());
  let editing = $state(false);

  function saveLayout(l: Layout) {
    layout = l;
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(l));
  }

  /** Built into the CPU: it has next to no memory of its own, and Windows is all that reports on it. */
  const INTEGRATED_MEMORY_LIMIT = 1024 ** 3;
  const isIntegrated = (g: Gpu) => g.source === 'windows' && (g.mem_total ?? 0) < INTEGRATED_MEMORY_LIMIT;

  /** Every tile this machine can show, in the default order. */
  let available = $derived.by((): Tile[] => {
    if (!latest) return [];
    // A graphics card makes the CPU's own graphics not worth a tile. Its use is still in Processes.
    const gpus = latest.gpus.some((g) => !isIntegrated(g)) ? latest.gpus.filter((g) => !isIntegrated(g)) : latest.gpus;
    return [
      { id: 'cpu', label: 'CPU' },
      { id: 'mem', label: 'Memory' },
      ...gpus.map((g) => ({ id: `gpu:${g.id}`, label: g.name, gpu: g })),
      { id: 'net', label: 'Network' },
      { id: 'disk', label: 'Disks' },
      { id: 'ports', label: 'Ports' },
      { id: 'processes', label: 'Processes' },
    ];
  });

  let ordered = $derived.by(() => {
    const rank = new Map(layout.order.map((id, i) => [id, i]));
    const out = available.filter((t) => rank.has(t.id)).sort((a, b) => rank.get(a.id)! - rank.get(b.id)!);
    // A tile never placed before (e.g. a new GPU) goes in at its default spot.
    available.forEach((t, i) => {
      if (!rank.has(t.id)) out.splice(Math.min(i, out.length), 0, t);
    });
    return out;
  });

  // While customizing, hidden tiles stay visible (dimmed) so they can be turned back on.
  let tiles = $derived(editing ? ordered : ordered.filter((t) => !layout.hidden.includes(t.id)));

  /** Saved order: the tiles present now, then any remembered ones not present (an unplugged GPU). */
  function withAbsent(ids: string[]) {
    return [...ids, ...layout.order.filter((id) => !ids.includes(id))];
  }

  function toggleTile(id: string) {
    const hidden = layout.hidden.includes(id) ? layout.hidden.filter((h) => h !== id) : [...layout.hidden, id];
    saveLayout({ order: withAbsent(ordered.map((t) => t.id)), hidden });
  }

  function resetLayout() {
    saveLayout({ order: [], hidden: [] });
  }

  // Dragging uses pointer events rather than HTML drag-and-drop, which Tauri's
  // file-drop handling can swallow in some windows.
  let dragId = $state<string | null>(null);

  function startDrag(e: PointerEvent, id: string) {
    e.preventDefault();
    dragId = id;
    // The tile last swapped with is ignored until the pointer moves off it, so
    // tiles of different sizes don't flip back and forth.
    let lastSwap: string | null = null;

    const move = (ev: PointerEvent) => {
      const el = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>('[data-tile]');
      const over = el?.dataset.tile ?? null;
      if (over !== lastSwap) lastSwap = null;
      if (!over || over === id || over === lastSwap) return;
      const ids = ordered.map((t) => t.id);
      const from = ids.indexOf(id);
      const to = ids.indexOf(over);
      ids.splice(from, 1);
      ids.splice(to, 0, id); // moving down lands after `over`, moving up before it
      layout = { ...layout, order: withAbsent(ids) };
      lastSwap = over;
    };
    const up = () => {
      dragId = null;
      saveLayout(layout);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }

  // ---- Pop-out window --------------------------------------------------------
  const POPOUT_LABEL = 'system-monitor';
  let alwaysOnTop = $state(untrack(() => popout) && localStorage.getItem('sysmon-on-top') === '1');

  $effect(() => {
    if (!popout) return;
    const on = alwaysOnTop;
    localStorage.setItem('sysmon-on-top', on ? '1' : '0');
    getCurrentWebviewWindow().setAlwaysOnTop(on).catch(() => {});
  });

  async function openPopout() {
    const existing = await WebviewWindow.getByLabel(POPOUT_LABEL);
    if (existing) {
      await existing.show();
      await existing.unminimize();
      await existing.setFocus();
      return;
    }
    new WebviewWindow(POPOUT_LABEL, {
      url: '/system-monitor',
      title: 'System Monitor',
      width: 420,
      height: 760,
      minWidth: 300,
      minHeight: 300,
      resizable: true,
      // It draws its own title bar, in the app's theme.
      decorations: false,
    });
  }

  // ---- Formatting --------------------------------------------------------------
  function bytes(n: number | null | undefined, digits = 1): string {
    if (n === null || n === undefined) return '—';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let i = 0;
    let v = n;
    while (v >= 1024 && i < units.length - 1) {
      v /= 1024;
      i++;
    }
    return `${v.toFixed(i === 0 ? 0 : digits)} ${units[i]}`;
  }
  const rate = (n: number) => `${bytes(n)}/s`;
  const pct = (n: number | null | undefined) => (n === null || n === undefined ? '—' : `${Math.round(n)}%`);

  // Drives whose storage breakdown is showing, remembered between visits.
  const STORAGE_OPEN_KEY = 'sysmon-storage-open';
  let storageOpen = $state<string[]>(JSON.parse(localStorage.getItem(STORAGE_OPEN_KEY) ?? '[]'));

  function toggleStorage(mount: string) {
    storageOpen = storageOpen.includes(mount) ? storageOpen.filter((m) => m !== mount) : [...storageOpen, mount];
    localStorage.setItem(STORAGE_OPEN_KEY, JSON.stringify(storageOpen));
  }

  function uptime(s: number) {
    const d = Math.floor(s / 86400);
    const h = Math.floor((s % 86400) / 3600);
    const m = Math.floor((s % 3600) / 60);
    return d > 0 ? `${d}d ${h}h ${m}m` : h > 0 ? `${h}h ${m}m` : `${m}m`;
  }

  function tempClass(t: number | null) {
    if (t === null) return '';
    return t >= 85 ? 'hot' : t >= 75 ? 'warm' : '';
  }

  function coreColor(u: number) {
    // Light → strong blue as the core gets busier.
    return `rgba(88, 166, 255, ${0.15 + Math.min(u, 100) / 100 * 0.85})`;
  }
</script>

{#snippet topUsers(title: string, rows: Group[], value: (g: Group) => string, note?: string)}
  <div class="popover" role="tooltip" bind:offsetWidth={popW} bind:offsetHeight={popH} style="left: {popPos.x}px; top: {popPos.y}px">
    <div class="pop-title">{title}</div>
    {#if rows.length === 0}
      <div class="muted small">Nothing notable right now.</div>
    {:else}
      {#each rows as g (g.name)}
        <div class="pop-row">
          <span class="ellipsis" title={g.name}>{g.name}{#if g.count > 1}<span class="muted"> ×{g.count}</span>{/if}</span>
          <span class="mono">{value(g)}</span>
        </div>
      {/each}
    {/if}
    {#if note}<div class="pop-note">{note}</div>{/if}
  </div>
{/snippet}

<svelte:window bind:innerWidth={winW} bind:innerHeight={winH} />

<div class="sysmon" class:popout>
  <div class="toolbar">
    <span class="title">System</span>
    {#if latest}
      <span class="muted small">Up {uptime(latest.uptime_s)}</span>
    {/if}
    <span class="spacer"></span>
    {#if editing}
      <button class="btn" onclick={resetLayout} title="Show every tile in the default order">Reset</button>
    {/if}
    <button class="btn" class:primary={editing} onclick={() => (editing = !editing)} title="Choose which tiles show and drag them into order">
      {editing ? 'Done' : 'Customize'}
    </button>
    {#if popout}
      <label class="toggle" title="Keep this window above other windows">
        <input type="checkbox" bind:checked={alwaysOnTop} />
        Always on top
      </label>
    {:else}
      <button class="btn" onclick={openPopout} title="Open in its own window, e.g. on another screen">
        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path><polyline points="15 3 21 3 21 9"></polyline><line x1="10" y1="14" x2="21" y2="3"></line></svg>
        Pop out
      </button>
    {/if}
  </div>

  {#if error}
    <div class="empty"><p>Couldn't read system information.</p><p class="muted small">{error}</p></div>
  {:else if !latest}
    <div class="empty"><p class="muted">Collecting…</p></div>
  {:else}
    <div class="scroll">
      {#if tiles.length === 0}
        <div class="empty"><p class="muted">Every tile is hidden. Use Customize to show some.</p></div>
      {/if}
      <div class="cards" class:editing>
        {#each tiles as t (t.id)}
          <section
            class="card"
            class:processes={t.id === 'processes'}
            class:wide={t.id === 'ports' || t.id === 'disk' && latest.disks.some((d) => storageOpen.includes(d.mount))}
            class:off={layout.hidden.includes(t.id)}
            class:dragging={dragId === t.id}
            data-tile={t.id}
            role="group"
            aria-label={t.label}
            onmouseenter={(e) => { hovered = t.id; mouse = { x: e.clientX, y: e.clientY }; }}
            onmousemove={(e) => (mouse = { x: e.clientX, y: e.clientY })}
            onmouseleave={() => (hovered = null)}
          >
            {#if editing}
              <div class="edit-bar">
                <button class="handle" onpointerdown={(e) => startDrag(e, t.id)} title="Drag to move" aria-label="Move {t.label}">⠿</button>
                <span class="ellipsis" title={t.label}>{t.label}</span>
                <label class="toggle">
                  <input type="checkbox" checked={!layout.hidden.includes(t.id)} onchange={() => toggleTile(t.id)} />
                  Show
                </label>
              </div>
            {/if}
            {#if t.id === 'cpu'}
          <header>
            <h3>CPU</h3>
            <span class="big" style="color: #58a6ff">{pct(latest.cpu.usage)}</span>
          </header>
          <Sparkline values={cpuSeries} color="#58a6ff" />
          <div class="meta">
            <span title={latest.cpu.name}>{latest.cpu.name}</span>
            <span>
              {latest.cpu.physical_cores ?? '?'} cores / {latest.cpu.logical_cores} threads ·
              {(latest.cpu.freq_mhz / 1000).toFixed(2)} GHz
            </span>
          </div>
          <div class="cores" style="grid-template-columns: repeat({Math.min(latest.cpu.per_core.length, 16)}, 1fr)">
            {#each latest.cpu.per_core as u, i (i)}
              <div class="core" style="background: {coreColor(u)}" title="Thread {i}: {Math.round(u)}%"></div>
            {/each}
          </div>
            {:else if t.id === 'mem'}
          <header>
            <h3>Memory</h3>
            <span class="big" style="color: #a371f7">{bytes(latest.memory.used)}</span>
          </header>
          <Sparkline values={memSeries} color="#a371f7" />
          <div class="meta">
            <span>{bytes(latest.memory.used)} of {bytes(latest.memory.total)} ({pct((latest.memory.used / latest.memory.total) * 100)})</span>
            {#if latest.memory.swap_total > 0}
              <span>Page file {bytes(latest.memory.swap_used)} of {bytes(latest.memory.swap_total)}</span>
            {/if}
          </div>
            {:else if t.gpu}
              {@const gpu = t.gpu}
            <header>
              <h3 title={gpu.name}>GPU</h3>
              <span class="big" style="color: #3fb950">{pct(gpu.usage)}</span>
            </header>
            <Sparkline values={gpuSeries(gpu.id)} color="#3fb950" />
            <div class="meta">
              <span title={gpu.name}>{gpu.name}</span>
            </div>
            <div class="stats">
              {#if gpu.temp_c !== null}
                <div class="stat">
                  <span class="label">Temp</span>
                  <span class="value {tempClass(gpu.temp_c)}">{gpu.temp_c} °C</span>
                </div>
              {/if}
              {#if gpu.mem_total}
                <div class="stat">
                  <span class="label">VRAM</span>
                  <span class="value">{bytes(gpu.mem_used)} / {bytes(gpu.mem_total, 0)}</span>
                </div>
              {/if}
              {#if gpu.shared_used !== null && gpu.source === 'windows'}
                <div class="stat">
                  <span class="label">Shared</span>
                  <span class="value">{bytes(gpu.shared_used)}</span>
                </div>
              {/if}
              {#if gpu.power_w !== null}
                <div class="stat">
                  <span class="label">Power</span>
                  <span class="value">{gpu.power_w.toFixed(0)} W{#if gpu.power_limit_w} / {gpu.power_limit_w.toFixed(0)} W{/if}</span>
                </div>
              {/if}
              {#if gpu.clock_mhz !== null}
                <div class="stat">
                  <span class="label">Clock</span>
                  <span class="value">{gpu.clock_mhz} MHz</span>
                </div>
              {/if}
              {#if gpu.mem_clock_mhz !== null}
                <div class="stat">
                  <span class="label">Mem clock</span>
                  <span class="value">{gpu.mem_clock_mhz} MHz</span>
                </div>
              {/if}
              {#if gpu.fan_pct !== null}
                <div class="stat">
                  <span class="label">Fan</span>
                  <span class="value">{gpu.fan_pct}%</span>
                </div>
              {/if}
            </div>
            {#if gpu.mem_total && gpu.mem_used !== null}
              <div class="bar" title="VRAM in use"><div style="width: {(gpu.mem_used / gpu.mem_total) * 100}%; background: #3fb950"></div></div>
            {/if}
            {:else if t.id === 'net'}
          <header>
            <h3>Network</h3>
            <span class="net-now">
              <span style="color: #58a6ff">↓ {rate(latest.net.rx_bps)}</span>
              <span style="color: #f0883e">↑ {rate(latest.net.tx_bps)}</span>
            </span>
          </header>
          <Sparkline values={rxSeries} values2={txSeries} max={netMax} color="#58a6ff" color2="#f0883e" />
          <div class="meta">
            {#each latest.net.interfaces.slice(0, 3) as nic (nic.name)}
              <span class="row-between">
                <span class="ellipsis" title={nic.name}>{nic.name}</span>
                <span class="mono">↓ {rate(nic.rx_bps)} ↑ {rate(nic.tx_bps)}</span>
              </span>
            {/each}
          </div>
            {:else if t.id === 'disk'}
          <header><h3>Disks</h3></header>
          {#each latest.disks as d (d.mount)}
            <div class="disk">
              <div class="row-between">
                <span><strong>{d.mount}</strong> <span class="muted small">{d.name || ''} {d.kind !== 'Unknown(-1)' ? d.kind : ''}{d.removable ? ' · removable' : ''}</span></span>
                <span class="disk-right">
                  <span class="muted small">{bytes(d.available)} free of {bytes(d.total, 0)}</span>
                  <button
                    class="btn storage-btn"
                    class:primary={storageOpen.includes(d.mount)}
                    onclick={() => toggleStorage(d.mount)}
                    aria-expanded={storageOpen.includes(d.mount)}
                    title={storageOpen.includes(d.mount) ? 'Hide the storage breakdown' : `See what the space on ${d.mount} is used for`}
                  >Storage</button>
                </span>
              </div>
              <div class="bar"><div style="width: {d.total ? ((d.total - d.available) / d.total) * 100 : 0}%; background: {d.total && d.available / d.total < 0.1 ? '#f85149' : '#58a6ff'}"></div></div>
              <div class="muted small mono">Read {rate(d.read_bps)} · Write {rate(d.write_bps)}</div>
              {#if storageOpen.includes(d.mount)}
                <StorageBreakdown mount={d.mount} {popout} />
              {/if}
            </div>
          {/each}
            {:else if t.id === 'ports'}
              <PortsPanel {active} {popout} />
            {:else if t.id === 'processes'}
        <header>
          <button class="section-toggle" onclick={() => (showProcesses = !showProcesses)} aria-expanded={showProcesses}>
            <span class="chevron" class:closed={!showProcesses}>▾</span>
            <h3>Processes</h3>
            <span class="muted small">{processes.length}</span>
          </button>
          {#if showProcesses}
            <span class="proc-tools">
              <label class="toggle" title="Add up processes with the same name, e.g. all brave.exe">
                <input type="checkbox" bind:checked={grouped} />
                Group by app
              </label>
              <input class="filter" type="search" placeholder="Filter by name or PID" bind:value={filter} aria-label="Filter processes" />
            </span>
          {/if}
        </header>
        {#if showProcesses}
          <div class="table-wrap">
            <table>
              <thead>
                <tr>
                  <th class="col-name"><button class:active={sortKey === 'name'} onclick={() => (sortKey = 'name')}>Name</button></th>
                  <th class="num col-cpu"><button class:active={sortKey === 'cpu'} onclick={() => (sortKey = 'cpu')}>CPU</button></th>
                  <th class="num col-mem"><button class:active={sortKey === 'mem'} onclick={() => (sortKey = 'mem')}>Memory</button></th>
                  <th class="num col-gpu"><button class:active={sortKey === 'gpu'} onclick={() => (sortKey = 'gpu')}>GPU</button></th>
                  <th class="num col-vram"><button class:active={sortKey === 'vram'} onclick={() => (sortKey = 'vram')} title="Dedicated GPU memory">VRAM</button></th>
                  <th class="num col-disk"><button class:active={sortKey === 'disk_bps'} onclick={() => (sortKey = 'disk_bps')}>Disk</button></th>
                  <th class="num col-pid">{grouped ? 'Count' : 'PID'}</th>
                  <th class="col-end"></th>
                </tr>
              </thead>
              <tbody>
                {#each shownRows as row (grouped ? row.name.toLowerCase() : row.pids[0])}
                  <tr>
                    <td class="ellipsis col-name" title={row.name}>{row.name}</td>
                    <td class="num mono col-cpu">{row.cpu.toFixed(1)}%</td>
                    <td class="num mono col-mem">{bytes(row.mem)}</td>
                    <td class="num mono col-gpu">{row.gpu >= 0.5 ? `${Math.round(row.gpu)}%` : '—'}</td>
                    <td class="num mono col-vram">{row.vram > 0 ? bytes(row.vram) : '—'}</td>
                    <td class="num mono col-disk">{row.disk_bps > 0 ? rate(row.disk_bps) : '—'}</td>
                    <td class="num mono muted col-pid">{grouped ? `×${row.count}` : row.pids[0]}</td>
                    <td class="actions col-end">
                      <button
                        class="end"
                        onclick={() => endTask(row)}
                        title={row.count > 1 ? `End all ${row.count}` : 'End task'}
                        aria-label="End {row.name}"
                      >✕</button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          {#if rowCount > MAX_PROCESS_ROWS && !filter}
            <p class="muted small more">Showing the top {MAX_PROCESS_ROWS} of {rowCount}. Filter to find others.</p>
          {/if}
        {/if}
            {/if}
          </section>
        {/each}
      </div>
    </div>
  {/if}

  {#if hovered && latest && !editing && !dragId}
    {@const hoverGpu = latest.gpus.find((g) => `gpu:${g.id}` === hovered)}
    {#if hovered === 'cpu'}
      {@render topUsers('Top CPU users', topBy('cpu'), (g) => `${g.cpu.toFixed(1)}%`, '% of the whole CPU.')}
    {:else if hovered === 'mem'}
      {@render topUsers('Top memory users', topBy('mem'), (g) => bytes(g.mem), "Won't add up to the total: Windows, drivers and file cache use the rest.")}
    {:else if hoverGpu}
      {@render topUsers('Top VRAM users', gpuTop(hoverGpu), (g) => `${bytes(g.vram)} · ${pct(g.gpu)}`, hoverGpu.top.length ? 'VRAM · GPU use' : 'Windows reports no per-app use for this GPU.')}
    {:else if hovered === 'net'}
      {@render topUsers('Top network users', [], () => '', 'Per-app network use needs event tracing on Windows, which this tool does not do yet.')}
    {:else if hovered === 'disk'}
      {@render topUsers('Top disk users', topBy('disk_bps'), (g) => rate(g.disk_bps), 'Reads + writes, all drives.')}
    {/if}
  {/if}
</div>

<style>
  .sysmon {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-main);
    color: var(--text-main);
    font-size: 13px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-panel);
    min-height: 40px;
    box-sizing: border-box;
  }
  .title {
    font-weight: 600;
    font-size: 14px;
  }
  .spacer {
    flex: 1;
  }
  .btn {
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 4px 10px;
    font-size: 12px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .btn:hover {
    background: var(--hover-bg);
  }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    cursor: pointer;
  }

  .scroll {
    flex: 1;
    overflow: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .popout .scroll {
    padding: 8px;
    gap: 8px;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 12px;
  }
  .popout .cards {
    gap: 8px;
  }
  .card {
    position: relative;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
  .popover {
    position: fixed;
    z-index: 1000;
    width: max-content;
    min-width: 200px;
    max-width: min(340px, calc(100vw - 8px));
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    pointer-events: none;
  }
  .pop-title {
    font-weight: 600;
    color: var(--text-muted);
    margin-bottom: 2px;
  }
  .pop-row {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    min-width: 0;
  }
  .pop-note {
    margin-top: 4px;
    color: var(--text-muted);
    font-size: 11px;
  }
  .card header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }
  h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }
  .big {
    font-size: 20px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .net-now {
    display: flex;
    gap: 10px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }
  .meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    color: var(--text-muted);
    min-width: 0;
  }
  .meta > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cores {
    display: grid;
    gap: 2px;
  }
  .core {
    height: 10px;
    border-radius: 2px;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(110px, 1fr));
    gap: 6px 12px;
  }
  .stat {
    display: flex;
    flex-direction: column;
  }
  .stat .label {
    font-size: 11px;
    color: var(--text-muted);
  }
  .stat .value {
    font-variant-numeric: tabular-nums;
  }
  .value.warm {
    color: #d29922;
  }
  .value.hot {
    color: #f85149;
    font-weight: 600;
  }
  .bar {
    height: 6px;
    background: var(--bg-main);
    border: 1px solid var(--border);
    border-radius: 3px;
    overflow: hidden;
  }
  .bar > div {
    height: 100%;
    transition: width 0.3s;
  }
  .disk {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .disk-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .storage-btn {
    padding: 1px 8px;
    font-size: 11px;
  }
  .disk + .disk {
    margin-top: 6px;
  }
  .row-between {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .mono {
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .muted {
    color: var(--text-muted);
  }
  .small {
    font-size: 11px;
  }

  /* Processes */
  .processes,
  .wide {
    grid-column: 1 / -1;
  }
  .edit-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: -4px -6px 0;
    padding: 4px 6px;
    border-radius: 4px;
    background: var(--bg-hover, rgba(127, 127, 127, 0.12));
    font-size: 12px;
  }
  .edit-bar .ellipsis {
    flex: 1;
    min-width: 0;
  }
  .handle {
    cursor: grab;
    touch-action: none;
    background: none;
    border: none;
    color: var(--text-muted);
    font-size: 14px;
    line-height: 1;
    padding: 2px 4px;
  }
  .editing .card {
    border-style: dashed;
    user-select: none;
  }
  .card.off {
    opacity: 0.45;
  }
  .card.dragging {
    outline: 2px solid var(--accent, #58a6ff);
    outline-offset: -1px;
  }
  .card.dragging,
  .card.dragging .handle {
    cursor: grabbing;
  }
  .btn.primary {
    background: var(--accent, #58a6ff);
    border-color: var(--accent, #58a6ff);
    color: #fff;
  }
  .processes header {
    align-items: center;
  }
  .section-toggle {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    background: none;
    border: none;
    color: inherit;
    padding: 0;
    cursor: pointer;
  }
  .chevron {
    display: inline-block;
    color: var(--text-muted);
    transition: transform 0.15s;
  }
  .chevron.closed {
    transform: rotate(-90deg);
  }
  .filter {
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 3px 8px;
    font-size: 12px;
    width: 180px;
    max-width: 50%;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
  }
  th,
  td {
    padding: 3px 6px;
    text-align: left;
  }
  th {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 600;
    border-bottom: 1px solid var(--border);
  }
  .col-cpu { width: 56px; }
  .col-mem { width: 76px; }
  .col-gpu { width: 48px; }
  .col-vram { width: 76px; }
  .col-disk { width: 84px; }
  .col-pid { width: 60px; }
  .col-end { width: 26px; }
  /* Narrow (e.g. the pop-out window): drop the less important columns. */
  .table-wrap {
    container-type: inline-size;
  }
  @container (max-width: 560px) {
    .col-disk,
    .col-pid {
      display: none;
    }
  }
  @container (max-width: 400px) {
    .col-gpu {
      display: none;
    }
  }
  .proc-tools {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .num {
    text-align: right;
  }
  th button {
    background: none;
    border: none;
    color: inherit;
    font: inherit;
    padding: 0;
    cursor: pointer;
  }
  th button.active {
    color: var(--border-focus);
  }
  tbody tr:hover {
    background: var(--hover-bg);
  }
  .actions {
    text-align: center;
  }
  .end {
    visibility: hidden;
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0 4px;
    border-radius: 3px;
  }
  tbody tr:hover .end {
    visibility: visible;
  }
  .end:hover {
    color: #f85149;
    background: var(--bg-main);
  }
  .more {
    margin: 4px 0 0;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    flex: 1;
    padding: 40px;
  }
  .empty p {
    margin: 0;
  }
</style>
