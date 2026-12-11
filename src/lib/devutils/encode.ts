// Base64 and URL encoding, UTF-8 safe.

function bytesToBinary(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return s;
}

export function bytesToBase64(bytes: Uint8Array, urlSafe = false): string {
  const b64 = btoa(bytesToBinary(bytes));
  return urlSafe ? b64.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : b64;
}

/** Accepts standard or URL-safe Base64, with or without padding or whitespace. */
export function base64ToBytes(input: string): Uint8Array {
  let s = input.replace(/\s+/g, '').replace(/-/g, '+').replace(/_/g, '/');
  if (!/^[A-Za-z0-9+/]*={0,2}$/.test(s)) throw new Error('Not valid Base64: it may only contain A–Z, a–z, 0–9, + / (or - _) and = padding.');
  s = s.replace(/=+$/, '');
  if (s.length % 4 === 1) throw new Error('Not valid Base64: the length is off by one character.');
  s += '='.repeat((4 - (s.length % 4)) % 4);
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function base64Encode(text: string, urlSafe = false): string {
  return bytesToBase64(new TextEncoder().encode(text), urlSafe);
}

/** Decode to text. `binary` is true when the bytes aren't valid UTF-8 (e.g. an image). */
export function base64Decode(input: string): { text: string; binary: boolean; bytes: Uint8Array } {
  const bytes = base64ToBytes(input);
  try {
    return { text: new TextDecoder('utf-8', { fatal: true }).decode(bytes), binary: false, bytes };
  } catch {
    return { text: new TextDecoder('utf-8').decode(bytes), binary: true, bytes };
  }
}

/**
 * `component`: encode everything except letters, digits and - _ . ! ~ * ' ( )
 * (for a query value). Otherwise keep URL structure (: / ? # & =) intact.
 */
export function urlEncode(text: string, component = true): string {
  return component ? encodeURIComponent(text) : encodeURI(text);
}

/** Also turns + into a space, as in form-encoded query strings. */
export function urlDecode(text: string, plusAsSpace = true): string {
  return decodeURIComponent(plusAsSpace ? text.replace(/\+/g, ' ') : text);
}

/** Split a URL's query string into decoded name/value pairs, for display. */
export function parseQuery(text: string): [string, string][] | null {
  try {
    const q = text.includes('?') ? text.slice(text.indexOf('?') + 1) : text.includes('=') ? text : null;
    if (q === null) return null;
    return [...new URLSearchParams(q.split('#')[0]).entries()];
  } catch {
    return null;
  }
}
