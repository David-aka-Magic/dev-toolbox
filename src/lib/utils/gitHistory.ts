// Match src-tauri/src/git_history.rs.

export type CommitRef = { kind: 'branch' | 'remote' | 'tag'; name: string; current: boolean };

export type Commit = {
  hash: string;
  parents: string[];
  author: string;
  /** In seconds since 1970. */
  time: number;
  subject: string;
  refs: CommitRef[];
  head: boolean;
};

export type CommitFile = {
  path: string;
  orig_path: string | null;
  status: string;
  added: number | null;
  removed: number | null;
};

export type CommitDetails = { email: string; body: string; files: CommitFile[] };

export type Branch = {
  name: string;
  remote: boolean;
  current: boolean;
  upstream: string | null;
  gone: boolean;
  ahead: number;
  behind: number;
  time: number;
  subject: string;
  elsewhere: string | null;
};

export type Branches = {
  branches: Branch[];
  loose_commits: boolean;
  set_aside: string | null;
  fingerprint: string;
};

export type SwitchTarget =
  | { kind: 'branch' | 'remote'; name: string }
  | { kind: 'new'; name: string; from: string | null };

/** The time for today, and the date for anything before. */
export function shortTime(seconds: number): string {
  const date = new Date(seconds * 1000);
  const now = new Date();
  if (date.toDateString() === now.toDateString()) return date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  const year = date.getFullYear() === now.getFullYear() ? undefined : 'numeric';
  return date.toLocaleDateString([], { month: 'short', day: 'numeric', year });
}

export const fullTime = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString([], { dateStyle: 'full', timeStyle: 'short' });
