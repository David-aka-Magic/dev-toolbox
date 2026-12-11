<script lang="ts">
  // Shows a PDF with PDF.js, which draws the pages and handles selecting and finding text.
  // Only loaded once a PDF is opened, as it's large.
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  // This has to come before the viewer, which uses what it sets up.
  import * as pdfjs from 'pdfjs-dist';
  import { EventBus, FindState, LinkTarget, PDFFindController, PDFLinkService, PDFViewer } from 'pdfjs-dist/web/pdf_viewer.mjs';
  import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
  import 'pdfjs-dist/web/pdf_viewer.css';

  let {
    src,
    path,
    filename,
    hasPrevious = false,
    hasNext = false,
    onstep,
  }: {
    src: string;
    path: string;
    filename: string;
    /** Whether there are other PDFs before and after it in the folder. */
    hasPrevious?: boolean;
    hasNext?: boolean;
    onstep: (by: 1 | -1) => void;
  } = $props();

  pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

  /** Where vite.config.js puts the files PDF.js needs for some PDFs. */
  const DATA = '/pdfjs';
  const MAX_ZOOM = 10;
  const MIN_ZOOM = 0.1;

  let container: HTMLDivElement;
  let pagesBox: HTMLDivElement;
  let searchInput = $state<HTMLInputElement>();
  let passwordInput = $state<HTMLInputElement>();

  let loading = $state(true);
  let error = $state('');
  /** A link or button that didn't work, shown without hiding the PDF. */
  let message = $state('');
  let page = $state(1);
  let pageText = $state('1');
  let pageCount = $state(0);
  let zoom = $state(1);
  /** 'page-width', 'page-fit', 'auto', or nothing at a zoom that was picked. */
  let fit = $state('');

  let password = $state('');
  let askPassword = $state.raw<{ give: (password: string) => void; wrong: boolean } | null>(null);

  let searching = $state(false);
  let query = $state('');
  let found = $state({ current: 0, total: 0 });
  let findState = $state<number | null>(null);

  const eventBus = new EventBus();
  let viewer: PDFViewer | undefined;

  onMount(() => {
    const stop = new AbortController();
    const linkService = new PDFLinkService({ eventBus, externalLinkTarget: LinkTarget.BLANK });
    const findController = new PDFFindController({ eventBus, linkService });
    const view = new PDFViewer({
      container,
      viewer: pagesBox,
      eventBus,
      linkService,
      findController,
      // Shows what's filled in on a form. Nothing could save what's typed into one.
      annotationMode: pdfjs.AnnotationMode.ENABLE,
      annotationEditorMode: pdfjs.AnnotationEditorType.DISABLE,
      // Missing from its types, but it's how it stops listening to the window.
      ...{ abortSignal: stop.signal },
    });
    viewer = view;
    linkService.setViewer(view);

    eventBus.on('pagesinit', () => {
      view.currentScaleValue = 'auto';
      loading = false;
      container.focus({ preventScroll: true });
    });
    eventBus.on('pagechanging', (e: { pageNumber: number }) => {
      page = e.pageNumber;
      pageText = String(page);
    });
    eventBus.on('scalechanging', (e: { scale: number; presetValue?: string }) => {
      zoom = e.scale;
      fit = e.presetValue ?? '';
    });
    eventBus.on('updatefindmatchescount', (e: { matchesCount: typeof found }) => (found = e.matchesCount));
    eventBus.on('updatefindcontrolstate', (e: { state: number; matchesCount: typeof found }) => {
      findState = e.state;
      found = e.matchesCount;
    });

    // Not through onwheel, which can't stop the page from scrolling too.
    container.addEventListener('wheel', onwheel, { passive: false });
    const resized = new ResizeObserver(() => {
      if (fit && view.pdfDocument) view.currentScaleValue = fit;
    });
    resized.observe(container);

    let closed = false;
    let task: pdfjs.PDFDocumentLoadingTask | undefined;
    open();

    async function open() {
      try {
        const response = await fetch(src);
        if (!response.ok) throw new TypeError(`The file couldn't be read (${response.status})`);
        const data = new Uint8Array(await response.arrayBuffer());
        if (closed) return;
        task = pdfjs.getDocument({
          data,
          cMapUrl: `${DATA}/cmaps/`,
          standardFontDataUrl: `${DATA}/standard_fonts/`,
          wasmUrl: `${DATA}/wasm/`,
          iccUrl: `${DATA}/iccs/`,
          useWorkerFetch: false,
          enableXfa: true,
        });
        task.onPassword = async (give: (password: string) => void, reason: number) => {
          password = '';
          askPassword = { give, wrong: reason === pdfjs.PasswordResponses.INCORRECT_PASSWORD };
          await tick();
          passwordInput?.focus();
        };
        const pdf = await task.promise;
        if (closed) return;
        askPassword = null;
        pageCount = pdf.numPages;
        view.setDocument(pdf);
        linkService.setDocument(pdf);
        findController.setDocument(pdf);
      } catch (e) {
        if (closed) return;
        console.error('Could not open the PDF:', e);
        loading = false;
        askPassword = null;
        error =
          e instanceof pdfjs.InvalidPDFException
            ? "This isn't a PDF, or it's damaged."
            : e instanceof TypeError
              ? "This PDF couldn't be read. It may have been moved or deleted."
              : String(e instanceof Error ? e.message : e);
      }
    }

    return () => {
      closed = true;
      stop.abort();
      resized.disconnect();
      task?.destroy();
      viewer = undefined;
    };
  });

  // ── Moving around ──────────────────────────────────────────────────────────

  function goToPage() {
    const wanted = Math.round(Number(pageText));
    if (viewer && pageText.trim() && Number.isFinite(wanted)) {
      viewer.currentPageNumber = Math.min(pageCount, Math.max(1, wanted));
    }
    pageText = String(page);
  }

  function turnPage(by: 1 | -1) {
    if (by > 0) viewer?.nextPage();
    else viewer?.previousPage();
  }

  function zoomBy(scaleFactor: number, origin?: number[]) {
    if (!viewer?.pdfDocument) return;
    const next = zoom * scaleFactor;
    if (next > MAX_ZOOM || next < MIN_ZOOM) return;
    // The page is stretched until the zooming stops, and then drawn sharply.
    viewer.updateScale({ scaleFactor, drawingDelay: 300, origin });
  }

  function fitTo(value: 'page-width' | 'page-fit' | 'auto') {
    if (viewer?.pdfDocument) viewer.currentScaleValue = value;
  }

  function onwheel(e: WheelEvent) {
    if (!e.ctrlKey) return;
    e.preventDefault();
    if (e.deltaY) zoomBy(e.deltaY < 0 ? 1.1 : 1 / 1.1, [e.clientX, e.clientY]);
  }

  // ── Finding text ───────────────────────────────────────────────────────────

  async function openSearch() {
    if (!pageCount) return;
    const selected = getSelection()?.toString().trim() ?? '';
    const reopened = !searching;
    searching = true;
    if (selected && selected.length < 100 && !selected.includes('\n')) query = selected;
    await tick();
    searchInput?.focus();
    searchInput?.select();
    if (reopened && query) find();
  }

  function closeSearch() {
    searching = false;
    eventBus.dispatch('findbarclose', { source: window });
    container.focus({ preventScroll: true });
  }

  function find(again = false, backwards = false) {
    eventBus.dispatch('find', {
      source: window,
      type: again ? 'again' : '',
      query,
      caseSensitive: false,
      entireWord: false,
      highlightAll: true,
      findPrevious: backwards,
      matchDiacritics: false,
    });
  }

  const searchResult = $derived.by(() => {
    if (!query) return '';
    if (found.total) return `${found.current} of ${found.total}`;
    return findState === FindState.PENDING ? 'Searching…' : findState === FindState.NOT_FOUND ? 'Not found' : '';
  });

  // ── Links, keys and the default app ────────────────────────────────────────

  /** A link to a website goes to the browser. One to another page is followed by PDF.js. */
  function onclick(e: MouseEvent) {
    const href = (e.target as HTMLElement).closest('a[href]')?.getAttribute('href');
    if (!href || href.startsWith('#')) return;
    e.preventDefault();
    message = '';
    openUrl(href).catch((problem) => {
      console.error('Could not open the link:', problem);
      message = `This link couldn't be opened: ${href}`;
    });
  }

  async function openInDefaultApp() {
    message = '';
    try {
      await invoke('open_with_default_app', { path });
    } catch (e) {
      message = `Couldn't open it with the default app: ${e}`;
    }
  }

  // Before the window's own shortcuts, so that Escape closes the search and not the window.
  function onkeydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    const key = e.key.toLowerCase();
    if (e.ctrlKey && !e.altKey) {
      if (key === 'f') openSearch();
      else if (key === '=' || key === '+') zoomBy(1.25);
      else if (key === '-') zoomBy(1 / 1.25);
      else if (key === '0') fitTo('auto');
      // Would print the window with its buttons, and only the pages on screen.
      else if (key !== 'p') return;
    } else if (e.altKey || e.metaKey) {
      return;
    } else if (key === 'escape' && searching) {
      closeSearch();
    } else if (target.matches('input')) {
      return;
    } else if (key === 'arrowleft' || key === 'arrowright') {
      // Scrolls sideways instead when the page is wider than the window.
      if (container.scrollWidth > container.clientWidth + 1) {
        container.focus({ preventScroll: true });
        return;
      }
      turnPage(key === 'arrowright' ? 1 : -1);
    } else if (['arrowup', 'arrowdown', 'pageup', 'pagedown', 'home', 'end'].includes(key)) {
      // These scroll by themselves, as long as the focus isn't on a button.
      container.focus({ preventScroll: true });
      return;
    } else {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

<div class="pdf">
  <div class="toolbar">
    <div class="group">
      {#if hasPrevious || hasNext}
        <button class="words" disabled={!hasPrevious} onclick={() => onstep(-1)} title="Previous PDF in the folder (P)">‹ Previous file</button>
        <button class="words" disabled={!hasNext} onclick={() => onstep(1)} title="Next PDF in the folder (N)">Next file ›</button>
      {/if}
    </div>

    <div class="group">
      <button disabled={page <= 1} onclick={() => turnPage(-1)} title="Previous page (Left)" aria-label="Previous page">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="6 15 12 9 18 15" /></svg>
      </button>
      <button disabled={page >= pageCount} onclick={() => turnPage(1)} title="Next page (Right)" aria-label="Next page">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="6 9 12 15 18 9" /></svg>
      </button>
      <input
        class="page"
        inputmode="numeric"
        aria-label="Page"
        bind:value={pageText}
        disabled={!pageCount}
        onfocus={(e) => e.currentTarget.select()}
        onblur={goToPage}
        onkeydown={(e) => {
          if (e.key === 'Enter') container.focus({ preventScroll: true });
        }}
      />
      <span class="count">of {pageCount || '–'}</span>
      <span class="line"></span>
      <button disabled={!pageCount} onclick={() => zoomBy(1 / 1.25)} title="Zoom out (Ctrl+-)" aria-label="Zoom out">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><line x1="5" y1="12" x2="19" y2="12" /></svg>
      </button>
      <button class="words zoom" disabled={!pageCount} onclick={() => fitTo('auto')} title="Back to the size it opened at (Ctrl+0)">{Math.round(zoom * 100)}%</button>
      <button disabled={!pageCount} onclick={() => zoomBy(1.25)} title="Zoom in (Ctrl++)" aria-label="Zoom in">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><line x1="5" y1="12" x2="19" y2="12" /><line x1="12" y1="5" x2="12" y2="19" /></svg>
      </button>
      <button class:on={fit === 'page-width'} disabled={!pageCount} onclick={() => fitTo('page-width')} title="Fit the width of the page" aria-label="Fit width">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><line x1="3" y1="4" x2="3" y2="20" /><line x1="21" y1="4" x2="21" y2="20" /><line x1="7" y1="12" x2="17" y2="12" /><polyline points="10 9 7 12 10 15" /><polyline points="14 9 17 12 14 15" /></svg>
      </button>
      <button class:on={fit === 'page-fit'} disabled={!pageCount} onclick={() => fitTo('page-fit')} title="Fit the whole page" aria-label="Fit page">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="4 9 4 4 9 4" /><polyline points="15 4 20 4 20 9" /><polyline points="20 15 20 20 15 20" /><polyline points="9 20 4 20 4 15" /></svg>
      </button>
    </div>

    <div class="group end">
      <button class:on={searching} disabled={!pageCount} onclick={() => (searching ? closeSearch() : openSearch())} title="Find in this PDF (Ctrl+F)" aria-label="Find">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="11" cy="11" r="7" /><line x1="21" y1="21" x2="16" y2="16" /></svg>
      </button>
      <button onclick={openInDefaultApp} title="Open with the default app, to print it or fill in a form" aria-label="Open with the default app">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M14 4h6v6" /><line x1="20" y1="4" x2="11" y2="13" /><path d="M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" /></svg>
      </button>
    </div>
  </div>

  {#if message}
    <p class="message" role="alert">{message} <button class="words" onclick={() => (message = '')}>OK</button></p>
  {/if}

  <div class="area">
    <!-- It scrolls, so it has to be able to have the focus for the keys that do that. The
         links in it can be used with the keyboard, which is a click as well. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
    <div class="pages" bind:this={container} tabindex="0" role="document" aria-label={filename} {onclick}>
      <div class="pdfViewer" bind:this={pagesBox}></div>
    </div>

    {#if searching}
      <div class="search">
        <input
          bind:this={searchInput}
          bind:value={query}
          placeholder="Find"
          aria-label="Find in this PDF"
          oninput={() => find()}
          onkeydown={(e) => {
            if (e.key === 'Enter') find(true, e.shiftKey);
          }}
        />
        <span class="result" role="status">{searchResult}</span>
        <button disabled={!found.total} onclick={() => find(true, true)} title="Previous match (Shift+Enter)" aria-label="Previous match">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="6 15 12 9 18 15" /></svg>
        </button>
        <button disabled={!found.total} onclick={() => find(true)} title="Next match (Enter)" aria-label="Next match">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polyline points="6 9 12 15 18 9" /></svg>
        </button>
        <button onclick={closeSearch} title="Close (Esc)" aria-label="Close the search">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><line x1="6" y1="6" x2="18" y2="18" /><line x1="18" y1="6" x2="6" y2="18" /></svg>
        </button>
      </div>
    {/if}

    {#if askPassword}
      <form
        class="cover"
        onsubmit={(e) => {
          e.preventDefault();
          askPassword?.give(password);
        }}
      >
        <p>{askPassword.wrong ? "That password didn't work. Try again." : 'This PDF needs a password.'}</p>
        <div class="row">
          <input type="password" autocomplete="off" aria-label="Password" bind:this={passwordInput} bind:value={password} />
          <button class="words primary" disabled={!password}>Open</button>
        </div>
      </form>
    {:else if error}
      <div class="cover" role="alert">
        <p>{error}</p>
        <button class="words primary" onclick={openInDefaultApp}>Try the default app</button>
      </div>
    {:else if loading}
      <p class="cover slow">Opening…</p>
    {/if}
  </div>
</div>

<style>
  .pdf { display: flex; flex-direction: column; height: 100%; background: var(--bg-main); color: var(--text-main); font-family: var(--font-global); font-size: 13px; }

  .toolbar { flex: none; display: flex; align-items: center; gap: 8px; padding: 5px 8px; background: var(--bg-panel); border-bottom: 1px solid var(--border); user-select: none; }
  .group { display: flex; align-items: center; gap: 3px; }
  /* The same width on both sides, to keep the page number in the middle. */
  .group:first-child, .group.end { flex: 1 1 0; }
  .group.end { justify-content: flex-end; }
  .line { width: 1px; height: 16px; margin: 0 6px; background: var(--border); }
  .count { color: var(--text-muted); white-space: nowrap; }

  button { display: flex; align-items: center; justify-content: center; padding: 5px; border: 0; border-radius: 4px; background: transparent; color: var(--text-main); font: inherit; cursor: pointer; }
  button:hover:not(:disabled) { background: var(--hover-bg); }
  button:disabled { opacity: 0.35; cursor: default; }
  button.on { background: var(--selection); color: var(--border-focus); }
  button:focus-visible { outline: 1px solid var(--border-focus); }
  .words { padding: 4px 8px; white-space: nowrap; }
  .words.zoom { min-width: 50px; font-variant-numeric: tabular-nums; }
  .words.primary:not(:disabled) { background: var(--border-focus); color: var(--accent-text); }

  input { box-sizing: border-box; padding: 4px 6px; border: 1px solid var(--border); border-radius: 4px; background: var(--bg-input); color: var(--text-main); font: inherit; }
  input:focus { outline: none; border-color: var(--border-focus); }
  .page { width: 48px; text-align: center; }

  .message { flex: none; display: flex; align-items: center; justify-content: space-between; gap: 12px; margin: 0; padding: 5px 12px; background: var(--selection); overflow-wrap: anywhere; }

  .area { flex: 1; min-height: 0; position: relative; }
  /* PDF.js needs it to be positioned like this. */
  .pages { position: absolute; inset: 0; overflow: auto; outline: none; }

  .search { position: absolute; top: 8px; right: 20px; z-index: 10; display: flex; align-items: center; gap: 3px; padding: 6px; border: 1px solid var(--border); border-radius: 6px; background: var(--bg-panel); box-shadow: 0 4px 16px rgba(0, 0, 0, 0.35); }
  .search input { width: 190px; }
  .result { min-width: 72px; padding: 0 4px; color: var(--text-muted); font-size: 12px; text-align: center; font-variant-numeric: tabular-nums; }

  .cover { position: absolute; inset: 0; z-index: 5; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; margin: 0; padding: 20px; background: var(--bg-main); text-align: center; }
  .cover p { margin: 0; max-width: 480px; overflow-wrap: anywhere; }
  .row { display: flex; gap: 6px; }
  /* Not for PDFs that are ready straight away. */
  .slow { color: var(--text-muted); animation: appear 0s 0.25s both; }
  @keyframes appear {
    from { visibility: hidden; }
    to { visibility: visible; }
  }

  @media (max-width: 720px) {
    .toolbar { flex-wrap: wrap; }
  }
</style>
