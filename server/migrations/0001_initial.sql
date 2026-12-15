-- toolkit-server's first tables. See docs/team-server-plan.md, section 8.
-- Secrets (`secrets`, `member_keys`) come with encrypted sharing in Phase 2.

-- People who can sign in. The first one is made by POST /api/setup and is the admin.
CREATE TABLE users (
    id             UUID PRIMARY KEY,
    -- Always stored in lowercase, so "Sam" and "sam" are the same person.
    username       TEXT NOT NULL UNIQUE CHECK (username = lower(username)),
    -- Argon2id, in the PHC string format (it holds the salt and settings).
    password_hash  TEXT NOT NULL,
    -- Runs the server. Separate from a project's owner role.
    is_admin       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Set to stop someone signing in without deleting what they made.
    disabled_at    TIMESTAMPTZ
);

-- One row per signed-in device. Only a SHA-256 hash of the token is kept,
-- so a copy of the database can't be used to sign in.
CREATE TABLE sessions (
    id             UUID PRIMARY KEY,
    user_id        UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash     BYTEA NOT NULL UNIQUE,
    device_name    TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at     TIMESTAMPTZ NOT NULL
);
CREATE INDEX sessions_user_id ON sessions (user_id);

-- What people are invited to. IDs are text, like the app's, so a project keeps
-- its ID when it's shared.
CREATE TABLE projects (
    id             TEXT PRIMARY KEY,
    name           TEXT NOT NULL,
    -- Set for a user's hidden personal space, which only they belong to.
    personal_of    UUID UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    created_by     UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE members (
    project_id     TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    user_id        UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role           TEXT NOT NULL CHECK (role IN ('owner', 'editor', 'viewer')),
    joined_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, user_id)
);
CREATE INDEX members_user_id ON members (user_id);

-- Invite links and codes, made per project: one use, or seven days.
-- Only a hash of the code is kept.
CREATE TABLE invites (
    id             UUID PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    code_hash      BYTEA NOT NULL UNIQUE,
    role           TEXT NOT NULL CHECK (role IN ('editor', 'viewer')),
    created_by     UUID REFERENCES users (id) ON DELETE SET NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at     TIMESTAMPTZ NOT NULL,
    used_at        TIMESTAMPTZ,
    used_by        UUID REFERENCES users (id) ON DELETE SET NULL
);

-- The current state of every shared row: a Gantt task, a saved command, and so on.
CREATE TABLE items (
    project_id     TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    -- Which kind of row this is, such as 'gantt_task' or 'saved_command'.
    kind           TEXT NOT NULL,
    id             TEXT NOT NULL,
    fields         JSONB NOT NULL,
    version        BIGINT NOT NULL,
    deleted        BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by     UUID REFERENCES users (id) ON DELETE SET NULL,
    PRIMARY KEY (project_id, kind, id)
);

-- Every change the server has accepted, in order. Apps ask for "everything
-- after N" when they reconnect. It is also the log of who did what.
CREATE TABLE changes (
    seq            BIGSERIAL PRIMARY KEY,
    project_id     TEXT NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    kind           TEXT NOT NULL,
    item_id        TEXT NOT NULL,
    -- Only the fields that changed. Empty for a deletion.
    fields         JSONB NOT NULL DEFAULT '{}',
    -- The version the app had when it made the change, and the one it became.
    base_version   BIGINT NOT NULL,
    new_version    BIGINT NOT NULL,
    deleted        BOOLEAN NOT NULL DEFAULT FALSE,
    made_by        UUID REFERENCES users (id) ON DELETE SET NULL,
    made_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX changes_project_seq ON changes (project_id, seq);
