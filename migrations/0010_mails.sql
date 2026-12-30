-- Mails: an organizer's own wording per kind, and the outbox all replicas send from. Only adds to the schema.

-- A row only exists where the organizer changed the wording; otherwise the program's text applies.
CREATE TABLE mail_templates (
    organizer_id BIGINT UNSIGNED NOT NULL,
    kind         VARCHAR(16) CHARACTER SET ascii NOT NULL,
    subject      VARCHAR(150) NOT NULL,
    body         VARCHAR(4000) NOT NULL,
    PRIMARY KEY (organizer_id, kind),
    CONSTRAINT mail_templates_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Queued together with the change that causes it, rendered when it is sent. No address is stored here: it is read
-- from the order. `payload` (encrypted) is what cannot be read later: the order link or the organizer's message.
CREATE TABLE mails (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    order_id     BIGINT UNSIGNED NOT NULL,
    kind         VARCHAR(16) CHARACTER SET ascii NOT NULL,
    -- Set for mails an order gets only once; NULL for messages of the organizer.
    once_key     VARCHAR(40) CHARACTER SET ascii NULL,
    payload      VARBINARY(9000) NULL,
    status       VARCHAR(8) CHARACTER SET ascii NOT NULL DEFAULT 'queued',
    attempts     INT UNSIGNED NOT NULL DEFAULT 0,
    next_at      DATETIME NOT NULL,
    created_at   DATETIME NOT NULL,
    UNIQUE KEY mails_once (once_key),
    KEY mails_due (status, next_at),
    KEY mails_organizer (organizer_id, status, created_at),
    CONSTRAINT mails_order FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
