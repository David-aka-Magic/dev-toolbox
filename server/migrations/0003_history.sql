-- A row's history (GET /api/sync/history) reads its changes in order.
CREATE INDEX changes_item ON changes (project_id, kind, item_id, seq);
