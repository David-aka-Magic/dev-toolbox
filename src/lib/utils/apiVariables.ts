import type { ApiRequest } from '$lib/stores/apiStore';

/** What each variable stands for, by its name. */
export type VariableValues = Record<string, string>;

const VARIABLE = /\{\{\s*([^{}]+?)\s*\}\}/g;

export const hasVariables = (text: string) => text.search(VARIABLE) >= 0;

/**
 * Puts the values of variables like {{baseUrl}} in a text. A value can have variables in it
 * too. Those without a value stay as they are, and their names are added to `missing`.
 */
export function fillIn(text: string, values: VariableValues, missing = new Set<string>(), inside: string[] = []): string {
  return text.replace(VARIABLE, (whole, name: string) => {
    // One that's made of itself never ends.
    const value = Object.hasOwn(values, name) && !inside.includes(name) ? values[name] : '';
    if (!value) {
      missing.add(name);
      return whole;
    }
    return fillIn(value, values, missing, [...inside, name]);
  });
}

/** The address, with its variables filled in, but without the parameters. */
export function fillInUrl(url: string, values: VariableValues, missing = new Set<string>()): string {
  // For a {{baseUrl}} that ends with a slash, in front of /users.
  const joined = url.trim().replace(/(\{\{[^{}]+\}\})\/+/g, (_, variable: string) => {
    const value = fillIn(variable, values);
    return value.endsWith('/') ? variable : `${variable}/`;
  });
  const filled = fillIn(joined, values, missing);
  if (!filled || missing.size || /^[a-z][a-z\d+.-]*:\/\//i.test(filled)) return filled;
  // Without this, it would be taken for a page of the app.
  return (/^(localhost|127\.|0\.0\.0\.0|\[::1\])/i.test(filled) ? 'http://' : 'https://') + filled;
}

/** What to send for a request, and the variables in it that have no value. */
export function prepareRequest(request: ApiRequest, values: VariableValues) {
  const missing = new Set<string>();
  const fill = (text: string) => fillIn(text, values, missing);

  let url = fillInUrl(request.url, values, missing);
  const params = request.params
    .filter((p) => p.enabled && p.key)
    .map((p) => `${encodeURIComponent(fill(p.key))}=${encodeURIComponent(fill(p.value))}`)
    .join('&');
  if (params) url += (url.includes('?') ? '&' : '?') + params;

  const headers = request.headers.filter((h) => h.enabled && h.key).map((h) => [fill(h.key), fill(h.value)]);

  let body: string | undefined;
  if (['POST', 'PUT', 'PATCH'].includes(request.method) && request.bodyType !== 'none' && request.body) {
    const missingInBody = new Set<string>();
    body = fillIn(request.body, values, missingInBody);
    // Other things use {{ }} too, so in here only the names that are in the list count.
    for (const name of missingInBody) if (Object.hasOwn(values, name)) missing.add(name);
  }
  return { url, headers, body, missing: [...missing] };
}
