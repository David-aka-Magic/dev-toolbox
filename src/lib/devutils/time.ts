// Timestamp converter: reads Unix times (s / ms / µs / ns) and date strings.

export interface ParsedTime {
  date: Date;
  /** How the input was read, e.g. "Unix seconds". */
  from: string;
}

export function parseTime(input: string, now = Date.now()): ParsedTime | null {
  const s = input.trim();
  if (!s) return null;
  if (/^now$/i.test(s)) return { date: new Date(now), from: 'now' };

  if (/^-?\d+(\.\d+)?$/.test(s)) {
    const n = Number(s);
    const digits = s.replace(/^-/, '').split('.')[0].length;
    // Pick the unit by size: 10 digits ≈ seconds today, 13 ms, 16 µs, 19 ns.
    if (digits <= 11) return { date: new Date(n * 1000), from: 'Unix seconds' };
    if (digits <= 14) return { date: new Date(n), from: 'Unix milliseconds' };
    if (digits <= 17) return { date: new Date(n / 1000), from: 'Unix microseconds' };
    return { date: new Date(Number(BigInt(s.split('.')[0]) / 1000000n)), from: 'Unix nanoseconds' };
  }

  // Windows FILETIME / .NET ticks are too niche; everything else goes to Date.
  const d = new Date(s);
  if (!isNaN(d.getTime())) return { date: d, from: /z$|[+-]\d\d:?\d\d$/i.test(s) ? 'date with time zone' : 'local date' };
  return null;
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * 24 * 3600],
  ['month', 30 * 24 * 3600],
  ['week', 7 * 24 * 3600],
  ['day', 24 * 3600],
  ['hour', 3600],
  ['minute', 60],
  ['second', 1],
];

/** "3 hours ago", "in 2 days". */
export function relative(date: Date, now = Date.now()): string {
  const diff = (date.getTime() - now) / 1000;
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' });
  for (const [unit, secs] of UNITS) {
    if (Math.abs(diff) >= secs || unit === 'second') return rtf.format(Math.round(diff / secs), unit);
  }
  return '';
}

export interface TimeRow {
  label: string;
  value: string;
}

export function timeRows(date: Date, now = Date.now()): TimeRow[] {
  const ms = date.getTime();
  const offsetMin = -date.getTimezoneOffset();
  const sign = offsetMin >= 0 ? '+' : '-';
  const off = `${sign}${String(Math.floor(Math.abs(offsetMin) / 60)).padStart(2, '0')}:${String(Math.abs(offsetMin) % 60).padStart(2, '0')}`;
  const pad = (n: number, w = 2) => String(n).padStart(w, '0');
  const localIso =
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}${off}`;
  return [
    { label: 'Local', value: date.toLocaleString(undefined, { dateStyle: 'full', timeStyle: 'long' }) },
    { label: 'Relative', value: relative(date, now) },
    { label: 'ISO 8601 (UTC)', value: date.toISOString() },
    { label: 'ISO 8601 (local)', value: localIso },
    { label: 'Unix seconds', value: String(Math.floor(ms / 1000)) },
    { label: 'Unix milliseconds', value: String(ms) },
    { label: 'RFC 2822 / HTTP', value: date.toUTCString() },
  ];
}
