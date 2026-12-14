// How to type a command of several lines into a shell so that nothing runs until
// Enter is pressed. A plain line break counts as Enter, and no one method suits every
// shell (each of these was tried against the real shell):
//
// - PowerShell: bracketed paste holds the lines back but runs them in reverse order.
//   Shift+Enter key events add lines to what's being typed, as they do by hand.
// - Bash: bracketed paste holds the lines back and runs them in order.
// - Command Prompt: can't hold several lines. Bracketed paste runs them together into
//   one broken line, so they go in as one line joined with &, which runs each in turn
//   whether or not the last one worked, just as separate lines would.

const ESC = '\x1b';
/** Shift+Enter pressed and released, as Windows console key events. */
const SHIFT_ENTER = `${ESC}[13;28;13;1;16;1_${ESC}[13;28;13;0;16;1_`;
const TAB_AS_SPACES = '    ';

export type ShellKind = 'powershell' | 'cmd' | 'bash';

/** Which kind of shell a terminal profile, or the path of a custom shell, starts. */
export function shellKind(profile: string): ShellKind {
  const name = profile.toLowerCase();
  if (name.includes('bash') || name.includes('wsl')) return 'bash';
  if (name === 'cmd' || name.endsWith('cmd.exe')) return 'cmd';
  return 'powershell';
}

const SHELL_LANGUAGES: Record<string, ShellKind> = {
  bash: 'bash', sh: 'bash', zsh: 'bash',
  powershell: 'powershell', pwsh: 'powershell', ps: 'powershell', ps1: 'powershell',
  cmd: 'cmd', bat: 'cmd', batch: 'cmd', dos: 'cmd',
};
/** Code labeled these could be for any shell, so it goes to the one in use. */
const ANY_SHELL_LANGUAGES = new Set(['shell', 'console', 'terminal']);

/** These can't be typed at a prompt, so they're saved as a script and that gets run. */
const NOTE_SCRIPT_LANGUAGES = new Set(['python', 'py', 'python3', 'lua']);
/**
 * Code snippets can also run these. Notes don't offer to, as JavaScript in a note is as
 * likely to be for a web page as something to run with Node.
 */
const SCRIPT_LANGUAGES = new Set([...NOTE_SCRIPT_LANGUAGES, 'javascript', 'js', 'node', 'typescript', 'ts']);

export function isScriptLanguage(language: string): boolean {
  return SCRIPT_LANGUAGES.has(language.toLowerCase());
}

/** Is a note's code block in this language something to run in a terminal? */
export function isCommandLanguage(language: string): boolean {
  const name = language.toLowerCase();
  return name in SHELL_LANGUAGES || ANY_SHELL_LANGUAGES.has(name) || NOTE_SCRIPT_LANGUAGES.has(name);
}

/** Can a code snippet in this language be run in a terminal? */
export function canRunSnippet(language: string): boolean {
  const name = language.toLowerCase();
  return name in SHELL_LANGUAGES || SCRIPT_LANGUAGES.has(name);
}

/** The shell a code block's language asks for, or null if any will do. */
export function languageShell(language: string): ShellKind | null {
  return SHELL_LANGUAGES[language.toLowerCase()] ?? null;
}

/** What to send a shell to type `command` without running it. */
export function commandInput(command: string, shell: ShellKind): string {
  // A pasted Enter or stray control key must not act on its own: only tabs and line breaks stay.
  const clean = command.replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/g, '');
  const lines = clean.split(/\r?\n/);

  switch (shell) {
    case 'bash':
      // Pasted, so a tab is a tab here and doesn't ask for completions.
      return `${ESC}[200~${lines.join('\n')}${ESC}[201~`;
    case 'powershell':
      return lines.map((line) => line.replaceAll('\t', TAB_AS_SPACES)).join(SHIFT_ENTER);
    case 'cmd':
      // A comment would swallow every command joined after it.
      return lines
        .map((line) => line.replaceAll('\t', TAB_AS_SPACES).trim())
        .filter((line) => line && !/^(rem(\s|$)|::)/i.test(line))
        .join(' & ');
  }
}
