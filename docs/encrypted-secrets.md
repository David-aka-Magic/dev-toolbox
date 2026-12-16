# Encrypted secrets: how they would work

This explains, in depth, how passwords and tokens could be shared through the team server without the server ever being able to read them. It's the design for the "Encrypted secrets" item in Phase 2 of [team-server-plan.md](team-server-plan.md), worked out against the code as it is now. Nothing here is built yet.

It's written to be read before building it. Each section says *what* happens, then *why*, and the building blocks are explained from the ground up, so none of it needs a day of research first. The short version of section 6 of the plan still holds: **we don't invent any encryption.** Every piece below is a standard construction from a widely used, reviewed library. Our job is to wire them together carefully.

Contents:

1. [What counts as a secret, and where they are today](#1-what-counts-as-a-secret-and-where-they-are-today)
2. [What it protects against, and what it doesn't](#2-what-it-protects-against-and-what-it-doesnt)
3. [The building blocks](#3-the-building-blocks)
4. [The keys this app would have](#4-the-keys-this-app-would-have)
5. [Walkthroughs](#5-walkthroughs)
6. [Where it fits into the code](#6-where-it-fits-into-the-code)
7. [The order to build it in](#7-the-order-to-build-it-in)
8. [Decisions to make first](#8-decisions-to-make-first)
9. [Mistakes to avoid](#9-mistakes-to-avoid)
10. [Words used here](#10-words-used-here)

---

## 1. What counts as a secret, and where they are today

| Secret | Where it is now | Syncs now? |
|---|---|---|
| SQL connection passwords | Windows Credential Manager, one entry per connection (`sql_client.rs`, `KEYRING_SERVICE`). The connection itself is in `toolkit.db`, without its password. | No. SQL connections don't sync at all yet. |
| API environment values | `toolkit.db`, as plain text inside each variable's JSON (`environmentStore.ts`: `Variable.values`). There's no way to mark one as secret. | No. API environments don't sync yet. |
| Tokens (in API variables, or later in other tools) | Wherever the tool keeps them; today that's the API variables above. | No. |
| Your team server sign-in | Credential Manager (`team_server.rs`). | Never: each computer signs in by itself. |

So **nothing secret leaves your computer today**, and that has to stay true by default. Two things come before encryption is any use:

- SQL connections and API environments have to be able to sync and be shared at all, the way saved commands now can. That's ordinary sync work (the `Table` list in `sync_store.rs`, plus a link kind for API collections).
- API variables need a **secret** tick, so the app knows which values to treat this way. A value without it syncs like any other text.

Once those exist, a secret field is just one more field in a row, which sync sends as an **envelope** (a small JSON object holding scrambled bytes) instead of as text.

## 2. What it protects against, and what it doesn't

Being honest about this matters more than anything else in the design. "Encrypted" means nothing until it's clear *from whom*.

| Someone who... | Can they read the secrets? |
|---|---|
| Copies the server's database, or a backup file from `server/backups` | **No.** They get envelopes, and the keys to open them are never on the server in a usable form. |
| Runs the server (the host, even if it's you) and looks at the database | **No**, for the same reason. |
| Watches the network | **No.** Tailscale already encrypts the traffic, and the secrets are encrypted again inside it. |
| Is a member of the project | **Yes.** Sharing a secret with a project means sharing it with its members. That's the point. |
| Was a member and was removed | They can still read **what they saw before**. Old values can't be unlearned. New values after the removal are safe from them (section 5.6). Change real passwords they knew. |
| Runs the server **and is actively malicious**, changing the server's code to lie | Partly. They can't read stored secrets, but they could try to hand out *their own* public key as if it were a new member's, so that members' apps seal the project key to them. The defence is comparing key fingerprints (section 5.3). Without that check, this design trusts the server to tell the truth about who's who, but not with the secrets themselves. |
| Has your unlocked Windows account | **Yes.** The keys are in Credential Manager, which any program running as you can read. This is the same as SQL passwords today. |

Things it doesn't hide: which fields are secret, roughly how long each one is (the ciphertext is the length of the text plus 40 bytes; section 9 covers padding), when it changed, and who changed it.

For 2 to 5 friends on a Tailscale network, the realistic risks are a backup file going somewhere it shouldn't, and the host being able to browse the database. This design covers both completely.

## 3. The building blocks

Five ideas carry the whole design. Each is a standard tool with a reviewed Rust library.

### 3.1 Random keys

A **key** here is 32 bytes (256 bits) from the operating system's cryptographic random number generator. In Rust that's `rand::rngs::OsRng`, or the `getrandom` crate, which on Windows calls `BCryptGenRandom`. 256 random bits can't be guessed: there are more possible keys than atoms in the observable universe.

Never use a seeded or "small, fast" generator for keys (such as `rand`'s `SmallRng`, or anything seeded from the time), never derive a key from a timestamp or an ID, and never let a person type a key. Keys come from `OsRng`.

### 3.2 Locking data with one key: authenticated encryption (AEAD)

To lock a secret with a key, we use **XChaCha20-Poly1305**, from the `chacha20poly1305` crate (RustCrypto). It's an **AEAD**, "authenticated encryption with associated data", and it does three things at once:

1. **Encrypts.** Without the key, the output looks like random bytes.
2. **Authenticates.** It adds a 16-byte **tag**. If anyone changes even one bit of the locked data, opening it fails with an error instead of giving back garbage. That stops someone with database access from tampering with a secret undetected.
3. **Binds associated data.** You can give it extra information, the **AAD**, that isn't encrypted but *must* match when opening. We use it to tie each envelope to its place: this project, this row, this field, this key version. Then someone with database access can't copy the encrypted production password into another row's field to trick an app into showing or sending it somewhere else. Opening would fail, because the AAD wouldn't match.

It also needs a **nonce** ("number used once"): 24 bytes that must never be used twice with the same key. The "X" in XChaCha20 means the nonce is 24 bytes instead of 12. That's big enough to just pick at random every time with no risk of a repeat, which is why we use the X version: no counters to keep in step across computers.

```
lock(key, nonce, plaintext, aad)  ->  ciphertext + tag
open(key, nonce, ciphertext + tag, aad)  ->  plaintext, or an error if anything was changed
```

Why not AES-GCM? It's equally standard, but it has a 12-byte nonce, which is too short to pick at random safely over many encryptions with one key, and it's only fast on chips with AES instructions. XChaCha20-Poly1305 has neither problem. Both are fine choices. XChaCha20 is the one with fewer ways to go wrong.

### 3.3 Locking data for a person: public-key encryption ("sealing")

A project key has to reach each member without the server seeing it. For that we use **public-key encryption**:

- Each person has a **key pair**: a **private key** they keep secret, and a **public key** they can give to anyone, including the server.
- Anyone can **seal** data *to* a public key. Only the matching private key can **open** it.

The construction is called a **sealed box**, from libsodium (`crypto_box_seal`), and the Rust version is the `crypto_box` crate (RustCrypto) with its `seal` feature. Under the hood it does this, and it helps to know the parts:

1. Make a throwaway key pair, used only for this one seal.
2. Combine the throwaway private key with the recipient's public key using **X25519**. This is a Diffie–Hellman key agreement on Curve25519: two parties each combine their own private key with the other's public key and arrive at the same shared secret, without that secret ever being sent.
3. Turn that shared secret into an encryption key, and lock the data with it (an AEAD, as in 3.2).
4. Send the throwaway public key along with the locked data. The recipient repeats step 2 from their side (their private key plus the throwaway public key) to get the same shared secret, and opens it.

The throwaway private key is then discarded, so not even the sender can open what they sealed. A sealed box adds 48 bytes: the 32-byte throwaway public key and a 16-byte tag.

**`age` instead?** The plan names the `age` crate as an option. It does the same job (X25519 recipients, ChaCha20-Poly1305) as a complete file format, and it's excellent for files. Here the things we seal are 32-byte keys, and `age` adds a header of a couple of hundred bytes for each one. `crypto_box`'s sealed boxes are the smaller, simpler fit, so this design uses them. Either is a sound, reviewed choice.

### 3.4 Fingerprints

A **fingerprint** is a short hash of a public key, shown so two people can check they have the same key. For example, the SHA-256 of the key, shown as 4 groups of 4 characters (`3F9K-QX2M-…`). The app already has `sha2`. Fingerprints are how you'd catch a server handing out a fake key (section 5.3).

### 3.5 Pairing your own computers: PAKE

Your second computer needs your private key. It can't come through the server in plain form, so the two computers need a private channel, set up with nothing but a short code you carry from one screen to the other.

The tool for this is a **PAKE**, a "password-authenticated key exchange". The `spake2` crate (RustCrypto) implements **SPAKE2**, the same PAKE that Magic Wormhole uses. Both computers feed in the short code. If the codes match, they end up with the same strong 256-bit key. If they don't, they end up with different keys and nothing works. The important property: **someone relaying the messages (the server) gets exactly one guess at the code per attempt**, and can't test guesses offline. So a short code like `428-917` is safe.

Why not "show a code on both screens and compare"? That's what the plan sketched first, and done naively it's weak here. If the code is a hash of the new computer's public key, a server in the middle can generate millions of its own key pairs offline until one hashes to the same 6 digits, which takes seconds. Comparison schemes can be made safe with an extra "commitment" step (Matrix's emoji verification does this), but that's a protocol with more moving parts. PAKE gets the same safety from a short code with one well-tested library. Typing the code into the new computer is also about as easy as comparing.

### 3.6 Key derivation, and why we mostly don't need it

A **KDF**, "key derivation function", turns one secret into a key, or into several. There are two kinds, and mixing them up is a classic mistake:

- **HKDF** (fast) is for turning an already-strong secret, like a Diffie–Hellman result or a PAKE key, into keys. The libraries above do this inside. We'd use it directly only to split one key into two for two purposes.
- **Argon2id** (deliberately slow, and it uses a lot of memory) is for turning a *human-chosen password* into a key, so that guessing is expensive. The server already uses it for sign-in passwords.

This design avoids human-chosen passwords for encryption entirely. Keys are random (3.1), and the recovery key (5.8) is random too. So Argon2id only comes in if we ever let people choose a recovery *passphrase*, and section 8 suggests we don't.

## 4. The keys this app would have

```
 Your computers                                    Team server (sees only the right-hand column)
 ───────────────────────────────────────────       ──────────────────────────────────────────────
 Your private key (X25519, 32 bytes)               Your public key, with its fingerprint
   in Credential Manager on each of them              (user_keys table)
   copied to a new computer only by pairing

 Personal space key (32 random bytes)              Sealed to your public key
   kept in memory/Credential Manager                  (member_keys: personal space, you, version 1)

 Project key for "Launch", version 2               Sealed separately to each member's public key
   kept in memory/Credential Manager                  (member_keys: Launch, sam, v2; Launch, you, v2; ...)

 The secret itself: "hunter2"                      An envelope:
   in Credential Manager, like SQL passwords          {"$secret":1,"key":2,"nonce":"…","data":"…"}
   now                                                inside the row's fields, as any other field
```

**One key pair per person, not per computer.** All your computers share one private key, copied by pairing. Then project keys are sealed once per *person*, and a new computer of yours can open everything at once. Per-computer keys would allow revoking a single lost laptop, but every project key would then need sealing for every computer of every member, and every member's app would have to keep up with everyone's computers. For a handful of friends, one key per person is the right trade. If a laptop is lost, you make a new key pair (section 5.7).

**The personal space is just a project with one member.** It gets a key and a sealed copy like any other. That way "my secrets between my own computers" and "secrets shared with friends" are the same code. This mirrors how sync already treats the personal space.

**Keys have versions.** Every project key has a number, starting at 1. Removing someone makes version 2 (section 5.6). Each envelope says which version locked it, so an app knows which key opens it.

## 5. Walkthroughs

Each walkthrough says what happens on which computer, and what the server sees.

### 5.1 First sign-in on a computer that has never had keys

1. The app asks the server whether this account already has a public key (`GET /api/keys/me`).
2. **No key yet (your first computer):**
   - It makes a key pair (3.3) and stores the private key in Credential Manager. That's a new entry next to the sign-in, for example service `dev-toolkit-secrets`, user `<server url> <user id>`.
   - It uploads the public key (`PUT /api/keys/me`).
   - It makes a personal space key, seals it to its own public key, and uploads that (`PUT /api/projects/personal-…/keys`, version 1).
3. **A key exists, but this computer doesn't have the private key:** this is your second computer. Secrets wait until you pair it (5.7). Everything that isn't secret syncs as normal. Secret fields show "Waiting for this computer to be added".

What the server sees: a public key, and one sealed box it can't open.

### 5.2 Sharing a project

When you choose **Share on the team server…** (today `team_share_project`), the app also:

1. makes a project key, version 1;
2. seals it to your own public key and uploads it;
3. re-encrypts any secrets the project's rows hold: from the personal space key to the project key.

The order matters. The sealed key must be on the server before any envelope locked with it, or your other computers would get envelopes they can't open yet. That's harmless (they'd show "waiting"), but untidy.

### 5.3 Someone joins

The server knows when someone joins (the invite is accepted), but it can't give them the project key. Only a member's app can, by sealing it to the newcomer's public key. So:

1. `GET /api/projects` (which every sync round already asks for) also says, for each project, which members **have no sealed copy of the current key**.
2. On its next round, the app of any member who has the key, owner or editor, seals the current key to each such member's public key and uploads it. Two members doing this at once is harmless: the server keeps the first copy and ignores the second.
3. Until then, the newcomer's app shows secret fields as "Waiting for someone in the project to be online". Usually that's a few seconds, since anyone online syncs every 30 seconds. With the online dots, the app can say who'd be able to do it.

**The trust question.** In step 2, the member's app seals to "Sam's public key" as the server reports it. A server that lies could report its own key instead. For friends this is unlikely, but it's cheap to make checkable: the members list shows each person's key fingerprint, and you can compare it with Sam's own Settings page, over a call or a message. The app can remember a fingerprint you've confirmed, and warn loudly if it ever changes. This is the same idea as Signal's safety numbers. Whether to make the check optional or required is in section 8.

### 5.4 Saving a secret

Say you tick **Share password with project** on a SQL connection in "Launch", and type `hunter2`.

1. The plaintext stays local, in Credential Manager, as SQL passwords already do. It never goes into `toolkit.db` in plain form, and never into the web page's storage.
2. For sync, the app builds the **AAD**: a fixed label, then each part separated by a zero byte, so no part can run into the next:

   ```
   "dev-toolkit secret v1" \0 <project id> \0 <kind, e.g. sql_connections> \0 <row id> \0 <field, e.g. password> \0 <key version>
   ```

3. It picks a random 24-byte nonce, and locks the text with the project key's current version (3.2).
4. It puts this **envelope** in the row's field in place of the text:

   ```json
   {
     "$secret": 1,
     "key": 2,
     "nonce": "q3V0…24 bytes in base64…",
     "data": "Jk8w…the locked text and its 16-byte tag, in base64…"
   }
   ```

   `"$secret": 1` is the envelope format's version, so it can change later. `"key"` is the project key's version.
5. The row syncs like any other row. The server stores the JSON as it is, and the merge rules in `toolkit_sync::merge` treat the envelope as one field value: the later change wins, as for any field.

**Don't re-lock an unchanged secret.** Every lock uses a fresh random nonce, so locking the same text twice gives different envelopes. If the app re-locked on every save, an unchanged password would look changed to sync, and edits on two computers would "conflict" over nothing. So the app keeps the last envelope it sent or received for each secret, and makes a new one only when the plaintext actually changes. Sync's shadows (`sync_shadow`) already hold the last envelope, which makes this straightforward.

### 5.5 Receiving a secret

When a row with an envelope comes in (in `sync_store::absorb`):

1. The app finds the project key of the envelope's version, opening its sealed copy with your private key the first time and remembering it while the app runs.
2. It rebuilds the AAD from what it knows (this project, this row, this field, the version in the envelope), and opens the envelope. If the AAD doesn't match, or a bit was changed, opening fails. The app then shows the secret as "couldn't be read", and doesn't use it.
3. It stores the plaintext in Credential Manager, and the envelope in the row as received. The row in `toolkit.db` holds only the envelope.

If the key version isn't available yet (5.3), the envelope waits in the row as it is, and opening is tried again once the key arrives. This is like the held rows sync has now.

### 5.6 Removing someone, or someone leaving

Sam is removed from "Launch". Sam's app had project key version 2, and may have copies of every envelope. So:

1. The app of whoever removed Sam, which is always an owner, makes **version 3**, seals it to each *remaining* member, and uploads those.
2. It re-locks every secret in the project with version 3 and pushes those rows. These are ordinary sync changes.
3. The server deletes Sam's sealed copies of every version.
4. From then on, the server **refuses envelopes locked with an older version** for that project, with a "the project's key changed, sync again" answer. That catches an editor whose app locked something with version 2 a moment before it heard about version 3. The server can read the `"key"` number: it isn't secret, only the data is.
5. The app tells the owner: "Sam could see these passwords before. Change them where they're used: …", with a list.

When someone *leaves* on their own, the same happens, done by the next owner's app that syncs, which the server prompts with a "needs a new key" flag on the project.

What this does and doesn't achieve: values set **after** the removal are safe from Sam. Values Sam already saw can't be taken back, which is why step 5 matters. No encryption scheme can do better. The passwords themselves have to change.

Old versions stay sealed to the remaining members, so older envelopes (for example, in the history planned for Phase 3) can still be opened.

### 5.7 Adding your second computer (pairing)

Your desk has your private key. Your new laptop is signed in but has none (5.1, step 3).

1. **Desk:** Settings → Team Server → **Add a computer**. The desk makes a random code, say `428-917`, shows it, and starts SPAKE2 with it. It posts SPAKE2's first message to the server (`POST /api/pairing`). One open pairing per account is enough, since both computers are signed in as you. The pairing lasts 10 minutes.
2. **Laptop:** you type `428-917`. It fetches the desk's message, runs its half of SPAKE2 with the code, and posts its own message back.
3. Both computers now hold the same 256-bit key, if and only if the codes matched (3.5).
4. **Desk:** it locks your private key with that key (an AEAD, 3.2) and posts it.
5. **Laptop:** it opens it and stores your private key in Credential Manager. If the code was wrong, opening fails. The pairing is then cancelled, and you start over with a new code: one guess per code.
6. The server deletes the pairing. The laptop can now open your personal space key and every project key from their sealed copies, since those are sealed to your public key, and it has the private half now.

What the server saw: two SPAKE2 messages, which are useless without the code, and one locked blob it can't open.

**A lost laptop.** If a computer with your private key is lost or stolen, choose **Make a new key** on another computer. It makes a new key pair, and starts a new key version, as in 5.6, for every project you're in, including your personal space. Members' apps don't need to do anything except open the new sealed copies. Then pair your other computers again.

### 5.8 Losing every computer: the recovery key

If every computer with your private key is gone, your secrets can't be opened. That's not a flaw. It's the same property that keeps the server from reading them. Everything that isn't secret is still on the server, and comes back when you sign in on a new computer. Shared secrets can be re-sealed to a new key of yours by another member (5.3). Only secrets in your **personal** space would be gone, and those you'd re-enter.

For that case, the app can offer a **recovery key**, which is optional:

- The app makes 20 random bytes and shows them as a code to print or save in a password manager, for example `RK7Q-M2XP-…` (base32, about 32 characters).
- It locks your private key with a key derived from the recovery code (HKDF is enough, because the code is random, not a chosen password), and uploads the locked copy (`PUT /api/keys/me/recovery`).
- On a new computer with no other computer to pair with, you type the recovery key, the app fetches the locked copy and opens it.

The server holds the locked copy but can't open it without the code.

### 5.9 Viewers

A viewer can look at a project and run its saved commands. Whether they can also open its secrets is a choice, listed in section 8. If yes, they're sealed a copy like everyone else. If no, the app doesn't seal the key to viewers, and their apps show secret fields as "Only editors and owners can see this". The server enforces nothing here either way, because it can't: whoever has the key can read.

## 6. Where it fits into the code

How it would hang together with what exists:

- **`crates/toolkit-sync/src/secrets.rs` (new).** Pure functions, no network and no database: making key pairs, `seal`/`open` for keys, `lock`/`unlock` for fields with the AAD, the envelope type, fingerprints, and the pairing steps as plain functions over messages. This is shared by the app and the server, like the change format. The server only needs the envelope type, to read `"key"` in step 4 of 5.6. All the tests for the cryptography live here, which keeps the risky code in one small, well-tested place.
- **Server, a new migration `0003_secrets.sql`.** Tables:
  - `user_keys`: user, public key, fingerprint, when it was made.
  - `member_keys`: project, user, key version, sealed key. This replaces the placeholder named in `0001_initial.sql`'s comment.
  - `projects` gains `key_version` and `needs_new_key`.
  - `recovery_keys`: user, locked private key.
  - `pairings`: user, messages, expiry.
- **Server, new endpoints**, all checking membership as `sharing.rs` does now: `GET/PUT /api/keys/me`, `GET /api/projects/{id}/keys` (your sealed copies) and `PUT` (sealing for others), the pairing steps under `/api/pairing`, and recovery. `sync::push` refuses envelopes with an old key version.
- **App, key storage.** A small module next to `team_server.rs`'s Credential Manager code, for the private key, plus project keys remembered in memory while the app runs (and `zeroize`d when dropped, section 9).
- **App, sync.** A `Table` gains the paths of its secret fields, for example `("data", "password")` for a field inside the JSON column. `collect` swaps plaintext for envelopes on the way out (only when it changed, 5.4), and `absorb`/`write_row` open envelopes on the way in (5.5). A secret that can't be opened yet waits, like `sync_held`.
- **App, local plaintext.** Credential Manager, as `sql_client.rs` does for passwords now, extended to API variables marked secret.
- **App, screens.**
  - The **Share password with project** tick, and the secret tick on API variables.
  - "Waiting…" states for secrets that can't be opened yet.
  - Fingerprints in the members list.
  - **Add a computer** and **Make a new key** in Settings → Team Server.
  - The recovery key.
  - The "change these passwords" list after a removal.

## 7. The order to build it in

Each step is about a session's work, and ends with something testable.

0. **Prerequisites.** SQL connections and API environments sync, and can be shared in a project, the way saved commands can now. API variables get the secret tick, with their values moved into Credential Manager. None of this is encryption, and it's useful by itself.
1. **`toolkit_sync::secrets`.** All the cryptography as pure functions, with tests:
   - lock then unlock gives the text back
   - a changed bit fails
   - a different AAD fails
   - a sealed key opens only with the right private key
   - two pairing sides with the same code agree, and with different codes don't
   - fixed test vectors for the envelope format, so it can't drift by accident.
2. **Keys on the server and in the app:** key pairs on first sign-in (5.1), the personal space key, and the new tables and endpoints.
3. **Secrets in the personal space:** envelopes in sync for your own computers (5.4, 5.5), and pairing (5.7). This is the first time a secret leaves a computer, and only to your own.
4. **Secrets in shared projects:** the project key on sharing (5.2), sealing for newcomers (5.3), and fingerprints.
5. **Removal and new keys** (5.6, and "Make a new key" in 5.7).
6. **Recovery key** (5.8).

Steps 1 and 2 can be reviewed on their own before any secret is ever sent anywhere, which is a good place to pause and read the code closely.

## 8. Decisions to make first

1. **Can viewers open secrets?** Suggested: **yes**. A viewer who can run a project's commands will usually need its connection details too. The alternative is a simple rule: don't seal to viewers.
2. **Is the fingerprint check optional or required?** Suggested: **optional, with a warning if a confirmed fingerprint ever changes.** Required checks get skipped by clicking through anyway, and for friends the threat is small.
3. **Recovery key: offer it, require it, or leave it out at first?** Suggested: **offer it** after the first secret is saved, once, and keep it in Settings. Losing personal secrets is recoverable by re-entering them, so it shouldn't block anyone.
4. **Random recovery code or a chosen passphrase?** Suggested: **random.** A chosen passphrase needs Argon2id with strong settings, and is still only as good as the passphrase.
5. **Which secrets are shared by default?** Suggested: **none.** Every secret stays local until you tick it, as the plan says (point 4 of section 6).
6. **Pad ciphertexts to hide lengths?** Suggested: **yes, to a multiple of 32 bytes.** It's one line, and it stops the length giving away, for example, a 4-digit PIN.

## 9. Mistakes to avoid

These are the classic ways a design like this goes wrong in the implementation, and how this one avoids each:

- **Reusing a nonce with the same key.** With ChaCha20-Poly1305, that can reveal both texts and let someone forge new ones. Avoided by 24-byte random nonces from `OsRng` every time, never a counter or a constant.
- **Leaving out the AAD.** An envelope could then be moved to another row or field and still open. Avoided by always building the AAD from project, kind, row, field and key version, in one function used for both locking and unlocking.
- **Writing your own construction.** For example "hash the key and XOR it", or putting a hash and a cipher together by hand. Avoided by using only `chacha20poly1305`, `crypto_box` sealed boxes and `spake2` as their documentation shows.
- **Comparing secrets or tags with `==`.** That can leak timing. The libraries compare tags themselves in constant time. Our code never compares secret bytes directly.
- **Logging secrets.** No `log::` line, error message or panic may include plaintext, keys or envelopes' contents. Wrap keys in types whose `Debug` prints `[secret]`.
- **Leaving keys in memory.** Use the `zeroize` crate, so key bytes are wiped when dropped. It's a small effort, and it keeps keys out of crash dumps and swap.
- **Plaintext in the web page.** The page should get a secret only at the moment it's shown or used, as the SQL tool does with passwords now, and never keep secrets in `localStorage` or a store that's saved.
- **Trusting the server's word about keys without a way to check.** That's covered by fingerprints (5.3).
- **Forgetting about old versions.** Removal must start a new key version (5.6). And the server must refuse old-version envelopes afterwards, or a slow app can quietly lock new secrets with the key a removed member has.
- **Silent failure.** A secret that can't be opened must say so in the interface, never show as empty, which someone might "fix" by typing a new value over the real one.

## 10. Words used here

- **AEAD**: authenticated encryption with associated data. Locks data and detects any change to it (3.2).
- **AAD**: associated data. Information that isn't secret but must match when opening, used here to tie an envelope to its place.
- **Envelope**: the JSON object that takes a secret field's place in a synced row (5.4).
- **Fingerprint**: a short hash of a public key, for people to compare (3.4).
- **Key pair**: a private key you keep and a public key anyone can have (3.3).
- **Key version**: which project key locked an envelope. A new one is made on removal (5.6).
- **Nonce**: a value used once per key, for each lock (3.2).
- **PAKE / SPAKE2**: a way for two computers to agree on a strong key from a short code, with only one guess for anyone in the middle (3.5).
- **Project key**: the 32-byte key that locks a project's secrets.
- **Sealed box**: data locked to someone's public key, which only their private key opens (3.3).
- **Tag**: the 16 bytes an AEAD adds, which detect changes.
- **X25519**: the key agreement inside sealing, on Curve25519 (3.3).
- **XChaCha20-Poly1305**: the AEAD used for every lock in this design (3.2).
