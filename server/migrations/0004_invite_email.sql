-- Invites sent by email (mail.rs): where to, and when last.
ALTER TABLE invites ADD COLUMN email TEXT;
ALTER TABLE invites ADD COLUMN emailed_at TIMESTAMPTZ;

-- Every email the server sent for someone, so one account can't send more than
-- MAX_EMAILS_PER_HOUR an hour.
CREATE TABLE sent_emails (
    sent_by        UUID REFERENCES users (id) ON DELETE CASCADE,
    sent_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX sent_emails_by ON sent_emails (sent_by, sent_at);
