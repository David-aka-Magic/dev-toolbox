// JWT decoding (and optional HMAC signature check). Never sends the token anywhere.
import { base64ToBytes, bytesToBase64 } from './encode';

export interface DecodedJwt {
  header: Record<string, unknown>;
  payload: Record<string, unknown>;
  signature: string;
  /** "header.payload", the part the signature covers. */
  signingInput: string;
}

export interface Claim {
  name: string;
  label: string;
  date: Date;
}

function decodePart(part: string, what: string): Record<string, unknown> {
  let text: string;
  try {
    text = new TextDecoder().decode(base64ToBytes(part));
  } catch {
    throw new Error(`The ${what} isn't valid Base64URL.`);
  }
  try {
    const v = JSON.parse(text);
    if (!v || typeof v !== 'object' || Array.isArray(v)) throw new Error();
    return v;
  } catch {
    throw new Error(`The ${what} isn't a JSON object.`);
  }
}

export function decodeJwt(token: string): DecodedJwt {
  const t = token.trim().replace(/^Bearer\s+/i, '');
  const parts = t.split('.');
  if (parts.length === 5) throw new Error('This looks like an encrypted JWT (JWE, 5 parts); its contents can only be read with the key.');
  if (parts.length !== 3) throw new Error(`A JWT has 3 parts separated by dots; this has ${parts.length}.`);
  return {
    header: decodePart(parts[0], 'header'),
    payload: decodePart(parts[1], 'payload'),
    signature: parts[2],
    signingInput: `${parts[0]}.${parts[1]}`,
  };
}

const TIME_CLAIMS: Record<string, string> = { iat: 'Issued', nbf: 'Not before', exp: 'Expires', auth_time: 'Authenticated' };

/** The time claims (exp, iat, nbf…) as dates. */
export function timeClaims(payload: Record<string, unknown>): Claim[] {
  return Object.entries(TIME_CLAIMS)
    .filter(([k]) => typeof payload[k] === 'number')
    .map(([k, label]) => ({ name: k, label, date: new Date((payload[k] as number) * 1000) }));
}

export type Validity = { state: 'valid' | 'expired' | 'not-yet' | 'no-expiry'; message: string };

export function validity(payload: Record<string, unknown>, now = Date.now()): Validity {
  const exp = typeof payload.exp === 'number' ? payload.exp * 1000 : null;
  const nbf = typeof payload.nbf === 'number' ? payload.nbf * 1000 : null;
  if (nbf !== null && now < nbf) return { state: 'not-yet', message: 'Not valid yet' };
  if (exp === null) return { state: 'no-expiry', message: 'No expiry (exp) set' };
  if (now >= exp) return { state: 'expired', message: 'Expired' };
  return { state: 'valid', message: 'Not expired' };
}

const HMAC: Record<string, string> = { HS256: 'SHA-256', HS384: 'SHA-384', HS512: 'SHA-512' };

export function canVerify(alg: unknown): boolean {
  return typeof alg === 'string' && alg in HMAC;
}

/** Check an HS256/384/512 signature with a shared secret. */
export async function verifyHmac(jwt: DecodedJwt, secret: string, secretIsBase64 = false): Promise<boolean> {
  const alg = jwt.header.alg as string;
  const hash = HMAC[alg];
  if (!hash) throw new Error(`Only HMAC tokens (HS256/384/512) can be checked here; this one uses ${alg}.`);
  const keyBytes = secretIsBase64 ? base64ToBytes(secret) : new TextEncoder().encode(secret);
  const key = await crypto.subtle.importKey('raw', keyBytes, { name: 'HMAC', hash }, false, ['sign']);
  const sig = new Uint8Array(await crypto.subtle.sign('HMAC', key, new TextEncoder().encode(jwt.signingInput)));
  return bytesToBase64(sig, true) === jwt.signature.replace(/=+$/, '');
}
