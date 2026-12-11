<script lang="ts">
  import { hideNotice, notice } from '$lib/stores/noticeStore';

  function act(run: () => unknown) {
    hideNotice();
    run();
  }
</script>

{#if $notice}
  {@const { text, about, failed, action } = $notice}
  <div class="notice" class:failed role="status">
    <span>{text}{#if about}{' '}<strong>{about}</strong>{/if}</span>
    {#if action}<button type="button" onclick={() => act(action.run)}>{action.label}</button>{/if}
    <button type="button" class="close" aria-label="Close" onclick={hideNotice}>×</button>
  </div>
{/if}

<style>
  .notice {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 1000;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 420px;
    padding: 10px 12px 10px 14px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-panel);
    color: var(--text-main);
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.3);
    font-size: 13px;
  }
  .notice.failed { border-color: #ef4444; }
  span { min-width: 0; overflow-wrap: anywhere; }
  button {
    border: 1px solid var(--border);
    background: transparent;
    color: var(--border-focus);
    border-radius: 5px;
    padding: 3px 10px;
    cursor: pointer;
    font: inherit;
  }
  button:hover { background: var(--hover-bg); }
  .close {
    border: none;
    padding: 0 4px;
    color: var(--text-muted);
    font-size: 16px;
    line-height: 1;
  }
</style>
