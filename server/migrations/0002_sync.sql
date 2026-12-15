-- What syncing needs on top of 0001. See crates/toolkit-sync/src/merge.rs.

ALTER TABLE items
    -- When each field last changed: {"name": {"version": 3, "role": "editor", "made_at": "..."}}.
    -- A change based on an older version than a field's is a conflict on that field.
    ADD COLUMN stamps        JSONB NOT NULL DEFAULT '{}',
    -- Who deleted the row and when, while it's deleted (`deleted` is true).
    ADD COLUMN deleted_stamp JSONB,
    -- The `changes.seq` of the row's latest change. Apps fetch the rows with
    -- a seq above the highest they've seen.
    ADD COLUMN seq           BIGINT NOT NULL DEFAULT 0;
CREATE INDEX items_project_seq ON items (project_id, seq);

ALTER TABLE changes
    -- False for a change that lost every conflict it was in, kept for the history.
    ADD COLUMN applied   BOOLEAN NOT NULL DEFAULT TRUE,
    -- What lost a conflict in this change, as toolkit-sync's `Overruled` list.
    ADD COLUMN overruled JSONB NOT NULL DEFAULT '[]';
