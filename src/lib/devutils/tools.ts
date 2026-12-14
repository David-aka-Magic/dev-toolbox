/** The small helpers in Dev Utilities, in the order they're listed. */
export const DEV_UTILITIES = [
  { id: 'json', name: 'JSON', hint: 'Format, minify and validate' },
  { id: 'encode', name: 'Base64 / URL', hint: 'Encode and decode' },
  { id: 'jwt', name: 'JWT', hint: 'Decode and check tokens' },
  { id: 'uuid', name: 'UUID', hint: 'Generate and inspect' },
  { id: 'hash', name: 'Hash', hint: 'MD5, SHA of text or files' },
  { id: 'time', name: 'Timestamp', hint: 'Unix time ⇄ dates' },
  { id: 'regex', name: 'Regex', hint: 'Test patterns live' },
  { id: 'diff', name: 'Text Diff', hint: 'Compare two texts' },
  { id: 'color', name: 'Color', hint: 'Convert, contrast, pick' },
  { id: 'logs', name: 'Log Viewer', hint: 'Read, search and follow logs' },
] as const;
