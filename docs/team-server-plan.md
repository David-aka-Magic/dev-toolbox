# Team Server: Design Plan

Status: Phase 1 done. The server runs in Docker with daily backups, and Projects, saved commands and Gantt charts sync between your own computers. Phase 2 (sharing with friends) has started: the server's side of invites and roles is done, and a project can be shared from the app, with inviting, joining, members and roles, leaving and stopping sharing. Saved commands can be shared in a project, with the check before running, the app shows who's online, and a project can be exported from one server and imported onto another. Phase 3 has started: items have a history with "put back", and the notes of a Vault node linked to a project sync, with two people's edits merged.

## 1. Goal

Let you use your Dev Toolkit data on several computers, and work on projects with a small group of friends (2–5 people).

- Free and self-hosted. A paid hosted version may come one day, but it isn't planned.
- The first things to share are **Gantt charts and saved commands**, followed by Projects, the Planner and Vault notes.
- Everything keeps working offline and catches up when the server can be reached again.

## 2. The big picture

```
 Your PC (Docker)                          A friend's PC
 ┌──────────────────────────┐              ┌──────────────────────┐
 │ toolkit-server (Rust)    │◄── Tailscale ─┤ Dev Toolkit app      │
 │ Postgres                 │              │ local SQLite         │
 └──────────▲───────────────┘              └──────────────────────┘
            │
 ┌──────────┴───────────────┐
 │ Your Dev Toolkit app     │   (it talks to the server like everyone else)
 │ local SQLite             │
 └──────────────────────────┘
```

- **The app** keeps storing everything in SQLite on each computer. It never needs the server in order to work.
- **The server** is a separate program, `toolkit-server`, that runs without the app. It ships as a Docker image with a `docker-compose.yml` that also starts Postgres. It holds shared data only, and it never runs commands or touches anyone's files.
- **The network** is Tailscale. Friends join your tailnet, or you share just the server machine with them. Tailscale encrypts the traffic between computers and keeps the server off the open internet, so there is no port forwarding.
- **Your PC is the host.** Friends sync while it's on. When it's off, their apps keep working and sync later. If that gets annoying, the same compose file runs on a VPS for about $5 a month, with no other changes.

## 3. What gets shared

Sharing is **per project**. A project is the unit you invite people to. Anything that isn't in a shared project stays on your own computers.

| Data | Where it lives today | Shared with the team? | Synced between your own computers? |
|---|---|---|---|
| Projects and links | `projects.db` | yes | yes |
| Gantt (tasks, links, milestones) | `gantt.db` | yes | yes |
| Saved commands | localStorage | yes, if they're in a project | yes |
| Planner (events, tasks, lists, time blocks) | `planner.db` | yes, if they're in a project | yes |
| Vault notes | Markdown files in a folder | yes, if the notes folder is linked to a project (done) | yes, the same way (done) |
| Snippets | localStorage | yes, if they're in a project | yes |
| API collections and environments | localStorage | yes, if they're in a project (secrets: see section 6) | yes |
| SQL connections and saved queries | localStorage | queries yes, passwords see section 6 | yes |
| Sticky notes | `sticky_notes.db` | no | yes |
| Time Tracker entries | `planner.db` | yes, if they're for a shared project (done) | yes (done) |
| Settings and theme | localStorage | no | look and behavior only, not paths or window sizes |
| Playlists, recent files, layouts | localStorage | no | no |
| Terminal, Docker, Git, files, System Monitor | live | never | never |

**Personal sync uses the same mechanism.** Every user gets a hidden personal space that only they belong to, and "sync between my computers" means syncing that space. That keeps it to one sync system instead of two.

**Project membership.** What belongs to a project is already recorded in the `project_links` table (`projects.db`). Folders, Gantt projects, Vault nodes, snippets, SQL connections, containers and logs can all be linked there. Saved commands have the `command` link kind (Phase 2). Planner items and API collections need link kinds of their own before they can be shared.

## 4. Accounts and sign-in

**Phase 1: usernames.**
- The first person to start a server creates the admin account.
- An owner invites people with an **invite code**, made per project, that works once, within seven days. (Done on the server: `server/src/sharing.rs`.)
- The person picks a username and password the first time they sign in.
- Passwords are stored with **Argon2id**, a slow, salted hash made for passwords. This is the job that "peppering" belongs to. A pepper is an extra secret mixed into password hashes, and it's optional; Argon2id with a salt per user is the standard answer.
- The app stores its sign-in token in Windows Credential Manager, not in a file or localStorage.

**Email, and Google sign-in (skipped).**
- Email invites are sent by the host's own server, through mail settings (SMTP) the host fills in, such as a Gmail app password or a service like Resend or Mailgun. It's optional: a server without them keeps working with invite codes. Nobody runs a central mail server, and hosts don't run their own mail server either, since mail from home servers mostly lands in spam.
- Google sign-in is skipped (decided December 2026). Either every host would register their own Google OAuth app, or one app ID would be built into the app, with every server depending on one Google project. Neither fits a few friends running their own servers. Come back to it only if hosting for others ever happens. If it does: Google's desktop flow (PKCE, a localhost redirect) in the app, and the server checks Google's ID token against Google's public keys.

**Several servers.** The app can be signed in to more than one server at once, such as yours and a friend's. Each project remembers which server it belongs to.

## 5. Roles

| Role | Can do |
|---|---|
| Owner | everything, plus invite and remove people, change roles and delete the project |
| Editor | add, change and delete items in the project |
| Viewer | read only |

The server enforces roles on every change. The app hiding buttons is only a convenience, not the protection.

## 6. Passwords and tokens inside projects (secrets)

This is the area to keep simple and leave to well-tested libraries. **We don't invent any encryption ourselves.** The design is worked out in depth, against the code as it is now, in [encrypted-secrets.md](encrypted-secrets.md), which explains each building block from the ground up. The summary below still holds, with two refinements from that write-up: sealed boxes from the `crypto_box` crate are the better fit than `age` for sealing 32-byte keys, and a second computer is added by typing a short code into it (a PAKE, the `spake2` crate) rather than comparing codes on two screens, which a server in the middle could fake.

What counts as a secret: SQL connection passwords, API environment values marked secret, and tokens.

How it works:
1. Each user has a key pair, generated by the app the first time they sign in. The private key stays in Windows Credential Manager, and only the public key goes to the server.
2. Each shared project has its own **project key**. The app encrypts it separately for each member with their public key, and the server stores those locked copies.
3. Secrets are encrypted in the app with the project key before they're sent. **The server only ever sees scrambled data.** Someone who copies the server's database can't read them, and neither can the person hosting it.
4. Sharing is opt-in for each secret. A connection or environment that's shared with a project has its password stay local unless you tick "Share password with project".
5. When someone is removed, the app makes a new project key and re-encrypts the secrets. You should still change any real password that person knew, and the app says so.

Library: the `age` crate (X25519 and ChaCha20-Poly1305), or libsodium's sealed boxes. Both are widely used and reviewed.

Your own secrets syncing between your own computers work the same way. Your personal space has its own key, and a second computer gets it from the first when you approve it, with a short code shown on both screens.

## 7. How syncing works

**Groundwork that every synced table has (done in Phase 0):**
- A text `id`. The SQLite tables already used text IDs.
- `sync_version`, `sync_updated_at` and `sync_dirty` columns, kept up to date by SQLite triggers (`src-tauri/src/sync_track.rs`), so the code that reads and writes the tables didn't change. `sync_dirty` is the outbox: 1 means "not sent yet".
- `sync_tombstones`: a deleted row leaves its key and when it went, so other computers learn about it. Deletions older than 90 days are forgotten.
- Who made each change: `changes.made_by` on the server, sent to the app as `changed_by` and in each row's history.
- Still to add when syncing is built: a copy of each row as the server last confirmed it, with the server's version of it. Tracking is per row, but conflicts are per field, so the app compares a row with that copy to send only the fields that changed (`changed_fields` in `crates/toolkit-sync/src/merge.rs`), and sends that copy's version as the version its change was based on.

**The flow:**
1. Every local change marks its row as not sent yet, with the version it had.
2. The app sends the outbox to the server. The first version uses plain HTTP: changes go a few seconds after an edit, and new ones are fetched every 30 seconds and when the window comes into focus. Live updates came later over a WebSocket (Phase 3): the server says when there's something to pull.
3. The server checks the person's role, applies the change, gives it a sequence number and tells the other connected apps.
4. Each app remembers the last sequence number it has, and asks for "everything after N" when it reconnects.

**Conflicts** follow your rule: role first, then the latest change. The server decides, so every computer ends up the same.
- A change based on the current version always applies. Someone who saw your edit and then changed it again isn't a conflict.
- Two changes to the **same field** based on the same old version are a conflict. The **higher role wins**; with equal roles, the **later change wins**.
- Changes to different fields of the same item both apply. If you move a Gantt task's dates while a friend renames it, both changes stick.
- A deletion and an edit its author hadn't seen are settled the same way. A row whose deletion was seen and is then made again simply comes back.
- "Later" means when the edit was made on the computer, not when the server got it, so an edit made offline on Monday and sent on Wednesday doesn't beat one made on Tuesday. A time later than the server's clock counts as the server's time, so a computer whose clock runs ahead can't win every conflict. Two changes with the same role and time keep what the server already has.
- The losing value is kept in the item's history, so nothing is silently lost.
- These rules are one function, `apply` in `crates/toolkit-sync/src/merge.rs`, with a test for each of them.

**Vault notes** are whole Markdown files, so "latest wins" would throw away a whole edit. The first version saves the losing version as `note (conflict from Sam).md` next to the original. Later, notes can merge both people's edits automatically with a text-merging library (Loro or Automerge).

**Saved commands from other people.** A shared command runs on *your* computer. The first time you run a command a teammate added or changed, the app shows the command and who changed it, and asks before running it. This is the main safety rule for teams.

## 8. The server program

**Where the code lives:** in this repository, not a new one. The server is still its own program and its own Docker image.

```
Dev-Toolkit/
  src/                  the app's screens
  src-tauri/            the app's Rust code
  server/               toolkit-server, its Dockerfile and docker-compose.yml
  crates/toolkit-sync/  code shared by the app and the server
```

Keeping them together means the app and server can't drift apart on the change format, the conflict rules or the encryption. A change that touches all three can also be tested as one. If the server ever needs its own release schedule or licence, the folder can move out later.

- Rust, using `axum` for HTTP and WebSockets and `sqlx` with Postgres.
- Shares a `toolkit-sync` crate with the app for the change format, the conflict rules and the encryption helpers.
- Database: Postgres, as you wanted. Locally everything stays SQLite. The sync format is the same for both, so the server's storage could change later without touching the app.
- Main tables: `users`, `sessions`, `projects`, `members` (with role), `invites`, `items` (project, kind, id, fields as JSON, version), `changes` (the sequence log), `secrets` (scrambled data), `member_keys`.
- Logins are rate-limited, and there's a log of who did what in each project.
- **Backups:** the compose file's `backup` service writes the whole database to one file once a day, into a folder you choose, and can put one back (`server/backup.sh`). It uses `pg_dump` from the same Postgres image as the database, because `pg_dump` has to be at least the database's version; that's why it isn't a `toolkit-server backup` command. Exporting one project and importing it onto another server is done in Phase 2: see there.

## 9. Legal and safety notes

For friends on your own PC over Tailscale, there's little to worry about. It's like sharing a folder. Before it's ever offered to the public or as a paid service, you'd need:
- terms of service and a privacy policy
- data deletion on request (GDPR and CCPA)
- a way to handle copyright complaints (a DMCA agent)
- a plan for illegal content reports
- secrets and probably all data end-to-end encrypted
- (already the case) the server holds no pictures, only text: see Phase 3

None of this is legal advice. It's something to check properly if that day comes.

## 10. Phases

Ticked items are done.

**Phase 0: groundwork. No server yet. Useful on its own. Done.**
- [x] Saved commands, snippets, API collections and environments, SQL connections and query history moved out of localStorage into `toolkit.db` (`src-tauri/src/local_data.rs`, `src/lib/data/savedList.ts`). They're moved automatically, once, the first time the new version runs. The old copy is left in place, unused.
- [x] Change tracking (version, time, not-sent flag, deletions) on every table in `toolkit.db`, `planner.db`, `gantt.db`, `sticky_notes.db` and `projects.db`.
- [x] **Settings → Backups** backs up each part (Vault notes, databases, settings) on its own schedule when it has changed, saves backups by hand, and puts back the parts you choose, saving a copy of how they were first (`src-tauri/src/data_backup.rs`).
- Kept in localStorage for now, as they belong to one computer: settings, the theme, playlists, colour palettes, pinned folders, layouts and other UI state. Settings that should follow you between computers move when they're needed (Phase 4).
- Moved to Phase 2: letting saved commands, Planner items and API collections belong to a project.

**Phase 1: the server and your own computers. Done.**
- [x] One Cargo workspace at the repository root for the app, `server/` and `crates/toolkit-sync`. The app moved from `rusqlite` 0.31 to 0.32 so that it and `sqlx` can share one copy of SQLite in the workspace's lock file.
- [x] `toolkit-server` in Docker with Postgres, and its first tables (`server/migrations`).
- [x] The admin account, made with a one-time setup code that the server prints in its log.
- [x] Sign-in and sign-out over HTTP. Sessions are random tokens; the server keeps only their SHA-256 hash, and a token ends after 90 days without use.
- [x] Wrong passwords are rate-limited per username, and at most one password hash per CPU core runs at once, so a burst of sign-ins can't use up the server's memory.
- [x] Sign-in from the app, with the token in Windows Credential Manager (**Settings → Team Server**, `src-tauri/src/team_server.rs`). The web page never sees the token.
- [x] A connection status in the title bar: connected, offline, a problem, or signed out by the server. It's checked every minute, when the window comes back into focus and when the network comes back.
- [x] "Synced" and "Syncing…" in that status, with when it last synced and how many changes are waiting.
- [x] The change format and the conflict rules, in `toolkit-sync` (`change.rs`, `merge.rs`).
- [x] The server's endpoints for sending changes and fetching new ones: `POST /api/sync/push` and `GET /api/sync/pull` (`server/src/sync.rs`). Pushes to one project take turns, so a pull can never skip a change that was still being saved. Each row keeps when each of its fields last changed (`items.stamps`), and changes that lost a conflict stay in `changes` with what lost.
- [x] Personal space sync for **Projects** (`src-tauri/src/sync_store.rs` for SQLite, `src-tauri/src/team_sync.rs` for the background loop). Changes go a few seconds after they're made; changes from elsewhere come every 30 seconds and when the window gets focus. Folder links sync as they are, and can point somewhere else on one computer only (`local_paths`).
- [x] "Not on this computer" for a missing folder in the project's window, page and Folder tile, with **Choose where it is…** for this computer only, and **Use the shared path** to go back.
- [x] Personal space sync for **saved commands** (the `command` list in `toolkit.db`'s `items`, as `saved_commands` on the server). Only that list of `toolkit.db` syncs. A command goes to the server as JSON, and the later edit to it wins as a whole.
- [x] Personal space sync for **Gantt charts**: their tasks, dependencies and milestones (`gantt.db`). A row can name several parents (a dependency names two tasks), and a subtask that comes in before its parent task waits for it within the same pull; links between rows are checked once a whole pull is written, so deletions can come in any order.
- [x] Server backups: a `backup` service in the compose file backs up once a day (or when the computer is next on), keeps 30 days, and restores, saving the current database first (`server/backup.sh`).

**Phase 2: friends.**
- [x] The server's side of sharing (`server/src/sharing.rs`): putting a project on the server, invite codes, members and roles. An invite code works once, within 7 days, and makes someone an editor or a viewer; only its hash is kept. Codes can be checked before they're used, and used by someone signed in or to make a new account. Owners change roles and remove people, members can leave, and a project always keeps an owner.
- [x] Sharing a project from the app: **Share on the team server…** in its window, and **Shared** on its page. Each row syncs with one *space*, the personal space or a shared project, through its root (a link's project, a task's chart), with its own shadows and pull position for each (`sync_space`, `sync_moved`). Only the computer where you share a project, or link a chart to a shared project, moves rows: they're sent to the shared project as new and deleted from the personal space. Other computers learn where rows belong from the list of shared projects and from what they pull. Decided: a project goes with its links and linked Gantt charts; a chart unlinked from a shared project stays shared; a shared project that's left, removed or deleted is removed from the computer.
- [x] Inviting from the app: making and cancelling invite codes, joining with a code in **Settings → Team Server**, the members list with roles, leaving, and stopping sharing (the owner keeps a copy in their personal space).
- [x] A viewer's changes: the server refuses them, so at the next sync the app puts a viewer's changes in that project back as the server has it, removes what they added, and shows a notice, instead of leaving them waiting to be sent forever (`sync_store::revert`). Charts and commands a viewer links to it stay in their personal space.
- [x] Exporting a project from one server and importing it onto another. `GET /api/projects/{id}/export` gives a JSON file (`ProjectExport`, format `dev-toolkit-project` version 1) with every row as the server has it, versions and stamps included, and who was in it. `POST /api/projects/import` puts it on another server with the importer as owner; each row gets a place in the new server's order of changes, logged as made by the importer. Accounts belong to a server, so people are invited again; the app lists them. On the computer that imports it, the project moves into the new shared project as when sharing. A computer that synced with the new server before joining has its copies in the personal space there: when a pulled row takes a root into a shared project, the copies it sent to the personal space are deleted there (`sync_store::claim`). When encrypted secrets come, their envelopes move as they are, but the keys need sealing again for the people on the new server.
- [x] Saved commands with the "check before running" rule. A command joins a project as a `command` link and is its own root, like a Gantt chart. The server sends who changed each row last (`changed_by`). `toolkit.db`'s `command_ok` keeps the text approved on this computer: written here, shared from here, or run after asking. A command in a shared project whose text isn't approved asks first; the personal space never does.
- [ ] Encrypted secrets. Designed in [encrypted-secrets.md](encrypted-secrets.md), with an order to build it in (its section 7); SQL connections and API environments syncing comes first.
- [x] Who's online, as a simple dot on each project: green next to **Shared** on the project page, and next to each person in the project's window. It comes from `sessions.last_used_at`: online means their app used the server in the last two minutes (`ONLINE_WITHIN_SECS`). The project list carries who's online, and the app passes it to the page every sync round.

**Phase 3: nicer teamwork.**
- [x] Merging Vault notes automatically. A whole Vault node (a folder of notes) is linked to a project and syncs with it, decided in section 11. Each note is a row of `vault_notes` in `projects.db`, rooted at the project like a link, so it goes wherever the project goes, shared or personal, and the server needed nothing new. `src-tauri/src/vault_sync.rs` keeps the rows and the files in step before each push and after each pull, telling an edit in the file from one from the server by the text it last saw on disk (`vault_disk`). Edits are merged line by line with a three-way merge (`diffy`): in the files, when a pull brings a change to a note edited here; on the server's answer, when a push loses or wins a conflict on `content` (`Table::text` in sync_store, merged from the shadow's text); and in the editor's save, which merges with whatever the file became since the editor read it. Only the same lines changed twice make a conflict, and then the other text is saved beside the note as `Note (conflict from Sam).md`, a note of its own. Chose a three-way text merge over Loro or Automerge: notes stay plain files and the server stays as it is, and for 2–5 people editing in turns it does the job; a CRDT is still the way if typing in the same paragraph at the same moment ever matters. Safety: a note deleted elsewhere goes to the Recycle Bin unless it changed here, a missing folder deletes nothing, each computer remembers where a node's notes are (`vault_folders`), so a rename elsewhere doesn't move them, and a node from someone else goes beside a same-named folder of other notes as "Name (synced)". Pushes are split at about 4 MB, and the server takes up to 16 MB.
- [x] Live updates, and who has a note open. The WebSocket from section 7 is `GET /api/live` (`server/src/live.rs`). It only nudges: after a push is saved, the server tells the project's other connected sessions `changed`, and each pulls as before, so the rules, roles and history stay in one place and the database needed nothing new. The same socket carries the notes each app has open (`open`, as note row IDs, which are the same on every computer), and the server sends each project's members `presence` when that changes. Who's connected is kept in memory, since the server is one process. Each connection checks its sign-in and projects every 30 seconds and pings the app. In the app, `src-tauri/src/team_live.rs` keeps the socket open while signed in, wakes team_sync on a nudge, and passes presence to the page as `vault-presence` ("Sam has this note open too" at the top of a note). A shared note is pushed as soon as the editor saves it (`team_sync::note_saved`), without a pull. When the socket is down, the 5-second polling while a shared note is open (`PULL_EVERY_LIVE`) still works, and it tries again after 2 seconds, then longer, up to a minute. Two people typing in the same lines at the same moment still makes a conflict copy: a CRDT is the way if that ever matters.
- [x] Pictures in shared notes: decided they don't sync (section 11, question 5), so the server never holds images and nobody running one has to answer for them. Pictures go in as links instead. A note with a picture written into its text (`data:image/`) is left out of syncing until it's taken out, and the page says which one (`vault_sync::holds_picture`); the server refuses one too (`sync::check_no_pictures`, also on import), and the app doesn't write one from the server. Pasting or dropping a picture into a note in a shared node asks first (**Keep it just for me**). A pasted link to a picture becomes `![](link)`, and in a synced note a picture that isn't on the computer says pictures don't sync instead of "not found". Linked pictures load from their site, which learns the note was opened: if that ever matters, ask before loading one.
- [x] History for each item, with "put back". `GET /api/sync/history` replays a row's logged changes into what it was after each (`toolkit_sync::history::replay`): `changes` keeps only what each change sent, and a field that lost a conflict is skipped. Putting back is a plain local edit of the row (`sync_store::put_back`), so it syncs and meets the conflict rules like any other, and nothing new is needed on the server. A deleted row comes back in the space it was in; a row stays under its root, and a parent that's gone stays gone. **History** is in a Gantt task's window, a saved command's menu and a project's window. History starts when a row reached its current space: the changes from before a project was shared stay in the owner's personal space and aren't shown. Not done yet: a list of deleted items to bring back, which the same functions can serve.
- [x] Notifications for things assigned to you: Gantt tasks, for now. Each pull, before its rows go in, `src-tauri/src/team_notify.rs` compares the tasks it brings with the shadow from the last pull: one whose `assigned_to` now names the signed-in username, and didn't before, changed by someone else (`changed_by`), is passed to the page (`team-task-assigned`), which shows a notice with **Open** and a Windows notification (`teamAssignedNotifications` in Settings). A space's first pull says nothing, since it brings everything. "Assigned to" stays free text, so a name that isn't an account still works; in a shared project the task's window suggests members' usernames. Nothing new was needed on the server. Someone who was offline hears at their first pull after. Not done: other kinds of things to assign.
- [x] Email invites, sent by the host's server when it has mail settings (`server/src/mail.rs`, `lettre` over rustls). Settings come from `SMTP_*` environment variables, not the database, so the mail password stays in `server/.env`; a server without them works as before, and `/health` says `can_email`. An invite can carry an email address: the server makes it and sends it in one transaction, so an email that's turned away leaves no invite. **Send again** gives an emailed invite a new code and another 7 days (codes are only kept as hashes, so the old one can't be sent again), and emailed invites that ran out stay listed for 30 days for that. `sent_emails` caps one account at 20 emails an hour (`MAX_EMAILS_PER_HOUR`). The address in the email is `PUBLIC_URL` if set, or else the one the inviter's app uses. The admin has **Send a test email**. Google sign-in is skipped unless hosting for others happens (section 4).

**Phase 4: syncing the rest.**
Order decided December 2026: the Planner, then snippets, then sticky notes. SQL connections and API collections and environments wait for encrypted secrets, since they hold passwords and tokens.
- [x] The Planner: events, task lists, tasks and time blocks (`PLANNER_TABLES` in sync_store), between the account's own computers only (`root: None`). Its tables were already tracked (Phase 0), so it joined `team_sync::databases` like Gantt, and the server needed nothing new. No table names another as a parent: a task's list, or a time block's event or task, can be gone, and the Planner already shows those without it (deleting a list clears its tasks' `list_id`, which syncs as a change to each task). The page reloads what it has loaded on `planner-changed`, and the Vault's day fetches again. Reminders fire on every computer that has the app open.
- [x] Snippets, between your own computers and with a shared project, like saved commands. A second `Table` over toolkit.db's `items`, scoped to `kind = 'snippet'` and its own root, so linking one to a shared project moves it there (`sync_store::share_snippet`, also when the project is shared, and from `project_link`), and an unlinked one stays shared. A snippet is one JSON field, so the later edit wins as a whole; there's nothing to approve, since a snippet isn't run. The page needed nothing: saved lists already reload on `saved-data-changed`.
- [x] Sticky notes, between your own computers only (`STICKY_TABLES`, `root: None`): text, color, size, tilt and stacks (`sticky_db::SYNCED`). Where a note is on the board, which is on top, popped-out windows, their spots on screen, "always on top" and spread-out stacks stay per computer. `sync_track::track_columns` makes only changes to the synced columns count, so moving a note sends nothing and doesn't hold up a pull. The board's x and y got defaults (the table is made again once, as SQLite can't change a default), so a note from another computer lands somewhere on the board. Pages already reloaded on `sticky-notes://changed`; after a sync, `sticky_commands::tidy_windows` closes the windows of notes deleted elsewhere and keeps one window per floating note or stack.
- [x] Time Tracker entries (December 2026, not in the original list): `time_entries` in `PLANNER_TABLES` with `root: Some("project_id")`, so an entry for a shared project goes to that project's space and everything else (no project, a typed name, a project that isn't shared) stays personal; a NULL root now means personal (`sync_store::root_value`). Sharing a project moves its entries there (`sync_store::share_time`), stopping sharing brings yours back, and leaving drops them. Moving an entry to or from a shared project deletes it from the old space (`sync_store::note_move`). Each entry carries `by_user`; `time_tracker::claim_mine` runs before each sync, fills it in for entries made before signing in and remembers who is timing on this computer, so lists, the running timer, stop, edit and delete only touch your own. A viewer can't time a shared project (`check_can_time`). The page shows one project's time, everyone's, from the project's Time tile. Fixed on the way: `team_sync` told table lists apart with `std::ptr::eq` on consts, which isn't guaranteed to work; it now checks which tables are in the list (`sync_store::has_kind`).
- [ ] Settings that should follow you, if they're missed.

**Maybe later:** hosting for others, a fee, and a web version.

## 11. Still to decide

1. ~~Does Vault sharing link a whole notes folder to a project, or pick notes one at a time?~~ Decided: a whole folder (a Vault node), subfolders included.
2. ~~Should a viewer be able to *run* a project's saved commands, or only see them?~~ Decided: run them, with the same check-first rule.
3. ~~What happens to a project's data on someone's computer when they leave?~~ Decided: it's removed from their computer. When the owner stops sharing, the owner keeps a copy in their personal space.
4. ~~Is one server per group enough, or should one server host many unrelated groups?~~ Decided: one group per server for now. The admin is a flag on the account (`users.is_admin`), separate from a project's owner role, so many groups stay possible later.
5. ~~Images in Vault notes: sync them as attachments with a size limit (for example 20 MB each)?~~ Decided: no. Pictures never go to the server, not even inside a note's text; shared notes link to pictures kept elsewhere.
