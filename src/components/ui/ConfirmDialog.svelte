<script lang="ts">
  import { onDestroy } from 'svelte';
  import { get } from 'svelte/store';
  import { settings } from '$lib/stores/settingsStore';
  import { dialogRequests, showMessage } from '$lib/utils/confirmDialog';
  import { playPopupSound } from '$lib/utils/popupSound';

  // Shows what confirmAction() and alert() ask for. The layout puts one in every window,
  // including a floating sticky note's, which leaves it very little room.
  let request = $derived($dialogRequests[0]);

  window.alert = (message?: unknown) => void showMessage(String(message ?? ''));

  // Where the mouse was last pressed while a dialog is up. A click outside the box only
  // means no when the press was outside it too: one that started somewhere else, like
  // the second click of a double-click that closed Windows' Open window, isn't meant for it.
  let pressedOn: EventTarget | null = null;

  /** A <dialog> opened this way is above everything else, and keeps Tab inside it. */
  function showModal(dialog: HTMLDialogElement) {
    pressedOn = null;
    const before = document.activeElement;
    dialog.showModal();
    if (get(settings).popupSound) playPopupSound().catch((e) => console.error('Could not play the pop-up sound:', e));
    dialog.querySelector<HTMLElement>(get(dialogRequests)[0]?.safe ? '.cancel' : '.confirm')?.focus();
    // It's taken off the page when answered, not closed, so the browser won't give focus back.
    return {
      destroy() {
        if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true });
      },
    };
  }

  /**
   * While it's open, the app's shortcuts and its menus that close on a click elsewhere
   * don't get to see what's meant for it. Listening from here, before the page is made,
   * puts this ahead of their listeners. The buttons still work: those need no listener.
   */
  function keepToDialog(e: Event) {
    if (!request) return;
    if (e.type === 'pointerdown') pressedOn = e.target;
    e.stopImmediatePropagation();
    if (!(e instanceof KeyboardEvent)) return;
    // Enter still held from the button that asked shouldn't answer as well.
    if (e.repeat && e.key === 'Enter') e.preventDefault();
    if (e.key === 'Escape') {
      e.preventDefault();
      request.answer(false);
    }
  }

  const kept = ['keydown', 'mousedown', 'pointerdown'];
  for (const type of kept) window.addEventListener(type, keepToDialog, true);
  onDestroy(() => {
    for (const type of kept) window.removeEventListener(type, keepToDialog, true);
  });

  function onclick(e: MouseEvent) {
    e.stopPropagation();
    // The dialog itself is only clicked outside its box, on what's behind it.
    if (e.target === e.currentTarget && pressedOn === e.currentTarget) request?.answer(false);
    pressedOn = null;
  }
</script>

{#if request}
  {#key request}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <dialog
      use:showModal
      role="alertdialog"
      aria-labelledby={request.title ? 'confirm-title' : 'confirm-message'}
      aria-describedby="confirm-message"
      {onclick}
      oncancel={(e) => { e.preventDefault(); request?.answer(false); }}
    >
      <div class="box">
        <div class="content">
          {#if request.title}<h2 id="confirm-title">{request.title}</h2>{/if}
          <p id="confirm-message" class:alone={!request.title}>{request.message}</p>
          {#if request.code}<pre class="code">{request.code}</pre>{/if}
        </div>
        <div class="buttons">
          {#if request.cancel}
            <button class="cancel" onclick={() => request?.answer(false)}>{request.cancel}</button>
          {/if}
          <button class="confirm" class:danger={request.danger} onclick={() => request?.answer(true)}>{request.confirm}</button>
        </div>
      </div>
    </dialog>
  {/key}
{/if}

<style>
  dialog {
    width: 380px;
    max-width: calc(100vw - 16px);
    max-height: calc(100vh - 16px);
    box-sizing: border-box;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-header);
    color: var(--text-main);
    font-family: var(--font-global);
    box-shadow: 0 10px 25px rgba(0, 0, 0, 0.5);
    animation: appear 0.12s ease-out;
  }

  dialog::backdrop {
    background: rgba(0, 0, 0, 0.5);
    backdrop-filter: blur(4px);
  }

  .box {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 18px);
  }

  .content {
    flex: 1;
    min-height: 0;
    padding: 18px 20px;
    overflow-y: auto;
  }

  h2 {
    margin: 0 0 8px;
    font-size: 1.05rem;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.9rem;
    line-height: 1.45;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  p.alone {
    color: var(--text-main);
  }

  pre.code {
    max-height: 40vh;
    margin: 12px 0 0;
    padding: 8px 10px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--bg-input);
    color: var(--text-main);
    font-family: 'Cascadia Mono', Consolas, monospace;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .buttons {
    display: flex;
    flex: none;
    justify-content: flex-end;
    gap: 8px;
    padding: 0 20px 18px;
  }

  button {
    padding: 7px 16px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg-input);
    color: var(--text-main);
    font-size: 0.85rem;
    cursor: pointer;
  }

  button:hover {
    filter: brightness(1.12);
  }

  button:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 2px;
  }

  .confirm {
    border-color: transparent;
    background: var(--border-focus);
    color: var(--accent-text);
  }

  .confirm.danger {
    background: #dc2626;
    color: #fff;
  }

  /* In the window of a small floating note. */
  @media (max-width: 320px) {
    .content { padding: 12px; }
    .buttons { padding: 0 12px 12px; }
    .buttons button { flex: 1; padding: 6px 8px; }
  }

  @keyframes appear {
    from { opacity: 0; transform: scale(0.96); }
  }
</style>
