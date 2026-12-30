-- Payments by hand and from bank statements. Only adds to the schema, so the program before keeps running.

-- When the person last noted a reminder for an open order.
ALTER TABLE orders
    ADD COLUMN reminded_at DATETIME NULL;

-- The history is never deleted: taking a payment back and refunding it are rows with a negative amount.
ALTER TABLE payments
    ADD COLUMN kind VARCHAR(8) CHARACTER SET ascii NOT NULL DEFAULT 'payment',
    ADD COLUMN transaction_id BIGINT UNSIGNED NULL;

-- Incoming money from bank statements. `details` (payer, account, purpose) is encrypted; the fingerprint keeps
-- the same booking from being read twice. status: open, matched or dismissed.
CREATE TABLE bank_transactions (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    fingerprint  BINARY(32) NOT NULL,
    booked_on    DATE NOT NULL,
    amount_cents BIGINT NOT NULL,
    details      VARBINARY(8000) NOT NULL,
    status       VARCHAR(10) CHARACTER SET ascii NOT NULL DEFAULT 'open',
    order_id     BIGINT UNSIGNED NULL,
    imported_at  DATETIME NOT NULL,
    UNIQUE KEY bank_transactions_once (organizer_id, fingerprint),
    KEY bank_transactions_status (organizer_id, status),
    KEY bank_transactions_order (order_id),
    CONSTRAINT bank_transactions_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id),
    CONSTRAINT bank_transactions_order_fk FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
