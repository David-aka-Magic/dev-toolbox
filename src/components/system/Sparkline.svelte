<script lang="ts">
  /**
   * A small line graph of the last `slots` values, newest on the right.
   * Optional second series (e.g. upload next to download).
   */
  let {
    values,
    values2 = undefined,
    max = 100,
    color = '#58a6ff',
    color2 = '#f0883e',
    height = 44,
    slots = 60,
  }: {
    values: number[];
    values2?: number[];
    max?: number;
    color?: string;
    color2?: string;
    height?: number;
    slots?: number;
  } = $props();

  const W = 100; // viewBox width; the SVG stretches to its container

  function points(vals: number[]): string {
    if (vals.length === 0) return '';
    const step = W / (slots - 1);
    const start = W - (vals.length - 1) * step;
    const top = max > 0 ? max : 1;
    return vals
      .map((v, i) => {
        const x = start + i * step;
        const y = height - (Math.min(Math.max(v, 0), top) / top) * (height - 2) - 1;
        return `${x.toFixed(2)},${y.toFixed(2)}`;
      })
      .join(' ');
  }

  function area(vals: number[]): string {
    const p = points(vals);
    if (!p) return '';
    const step = W / (slots - 1);
    const start = W - (vals.length - 1) * step;
    return `${start.toFixed(2)},${height} ${p} ${W},${height}`;
  }
</script>

<svg class="sparkline" viewBox="0 0 {W} {height}" preserveAspectRatio="none" style="height: {height}px" aria-hidden="true">
  <polygon points={area(values)} fill={color} opacity="0.15" />
  <polyline points={points(values)} fill="none" stroke={color} stroke-width="1.5" vector-effect="non-scaling-stroke" />
  {#if values2}
    <polyline points={points(values2)} fill="none" stroke={color2} stroke-width="1.5" vector-effect="non-scaling-stroke" />
  {/if}
</svg>

<style>
  .sparkline {
    display: block;
    width: 100%;
    background: var(--bg-main);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
</style>
