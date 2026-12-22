-- Organizers, roles per organizer and event, events with ticket types and quotas, orders, invoices and payments.
-- Only adds to the schema (going back to the program before: docs/BETRIEB.md). Times are UTC, except an event's
-- start, which is the local time at its venue. Money is in cents. Buyer data is stored encrypted.

CREATE TABLE organizers (
    id             BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name           VARCHAR(100) NOT NULL,
    -- Seller data printed on invoices; filled in before the first sale.
    address        VARCHAR(500) NOT NULL DEFAULT '',
    tax_number     VARCHAR(64)  NOT NULL DEFAULT '',
    iban           VARCHAR(34)  NOT NULL DEFAULT '',
    bic            VARCHAR(11)  NOT NULL DEFAULT '',
    invoice_format VARCHAR(40)  NOT NULL DEFAULT 'RE-{year}-{number:4}',
    created_at     DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE KEY organizers_name (name)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE events (
    id            BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id  BIGINT UNSIGNED NOT NULL,
    name          VARCHAR(150) NOT NULL,
    starts_at     DATETIME NOT NULL,
    location      VARCHAR(200) NOT NULL,
    status        VARCHAR(16) CHARACTER SET ascii NOT NULL DEFAULT 'draft',
    max_per_order INT UNSIGNED NOT NULL DEFAULT 10,
    created_at    DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    published_at  DATETIME NULL,
    KEY events_organizer (organizer_id, starts_at),
    CONSTRAINT events_organizer_fk FOREIGN KEY (organizer_id) REFERENCES organizers (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- `used` counts reserved and paid places; it only changes together with an order's status.
CREATE TABLE quotas (
    id       BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    event_id BIGINT UNSIGNED NOT NULL,
    capacity INT UNSIGNED NULL,
    used     INT UNSIGNED NOT NULL DEFAULT 0,
    CONSTRAINT quotas_event FOREIGN KEY (event_id) REFERENCES events (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE ticket_types (
    id          BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    event_id    BIGINT UNSIGNED NOT NULL,
    quota_id    BIGINT UNSIGNED NOT NULL,
    name        VARCHAR(100) NOT NULL,
    price_cents BIGINT UNSIGNED NOT NULL,
    tax_rate_bp INT UNSIGNED NOT NULL DEFAULT 1900,
    position    INT UNSIGNED NOT NULL DEFAULT 0,
    CONSTRAINT ticket_types_event FOREIGN KEY (event_id) REFERENCES events (id) ON DELETE CASCADE,
    CONSTRAINT ticket_types_quota FOREIGN KEY (quota_id) REFERENCES quotas (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE orders (
    id             BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id   BIGINT UNSIGNED NOT NULL,
    event_id       BIGINT UNSIGNED NOT NULL,
    token_hash     CHAR(64) CHARACTER SET ascii NOT NULL,
    status         VARCHAR(16) CHARACTER SET ascii NOT NULL,
    buyer_name     VARBINARY(600) NOT NULL,
    buyer_email    VARBINARY(600) NOT NULL,
    buyer_address  VARBINARY(2100) NOT NULL,
    email_lookup   BINARY(32) NOT NULL,
    total_cents    BIGINT UNSIGNED NOT NULL,
    created_at     DATETIME NOT NULL,
    reserved_until DATETIME NOT NULL,
    paid_at        DATETIME NULL,
    closed_at      DATETIME NULL,
    UNIQUE KEY orders_token (token_hash),
    KEY orders_lookup (organizer_id, email_lookup),
    KEY orders_due (status, reserved_until),
    CONSTRAINT orders_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id),
    CONSTRAINT orders_event FOREIGN KEY (event_id) REFERENCES events (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Name, price and tax rate are copied, so later changes to the ticket type do not change the order.
CREATE TABLE order_items (
    id               BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    order_id         BIGINT UNSIGNED NOT NULL,
    ticket_type_id   BIGINT UNSIGNED NOT NULL,
    quota_id         BIGINT UNSIGNED NOT NULL,
    name             VARCHAR(100) NOT NULL,
    quantity         INT UNSIGNED NOT NULL,
    unit_price_cents BIGINT UNSIGNED NOT NULL,
    tax_rate_bp      INT UNSIGNED NOT NULL,
    CONSTRAINT order_items_order FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- One row per organizer and year (year 0 when the number format has no year).
CREATE TABLE invoice_counters (
    organizer_id BIGINT UNSIGNED NOT NULL,
    year         INT UNSIGNED NOT NULL,
    last_number  BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (organizer_id, year)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Written once, never changed. `data` is the encrypted snapshot of everything printed on the invoice.
CREATE TABLE invoices (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    order_id     BIGINT UNSIGNED NOT NULL,
    kind         VARCHAR(16) CHARACTER SET ascii NOT NULL,
    number       VARCHAR(64) NOT NULL,
    cancels_id   BIGINT UNSIGNED NULL,
    total_cents  BIGINT NOT NULL,
    data         MEDIUMBLOB NOT NULL,
    issued_at    DATETIME NOT NULL,
    UNIQUE KEY invoices_number (organizer_id, number),
    UNIQUE KEY invoices_once (order_id, kind),
    CONSTRAINT invoices_order FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE payments (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    order_id     BIGINT UNSIGNED NOT NULL,
    amount_cents BIGINT NOT NULL,
    recorded_by  BIGINT UNSIGNED NULL,
    created_at   DATETIME NOT NULL,
    KEY payments_order (order_id),
    CONSTRAINT payments_order_fk FOREIGN KEY (order_id) REFERENCES orders (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Who looked up buyer data by address, and when. The address itself is not stored.
CREATE TABLE data_access_log (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    user_id      BIGINT UNSIGNED NOT NULL,
    email_lookup BINARY(32) NOT NULL,
    at           DATETIME NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Login brake shared by all replicas.
CREATE TABLE login_attempts (
    id        BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    key_hash  CHAR(64) CHARACTER SET ascii NOT NULL,
    attempted DATETIME NOT NULL,
    KEY login_attempts_key (key_hash, attempted),
    KEY login_attempts_age (attempted)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- A group without organizer applies everywhere; with organizer it is a role there, optionally for one event.
ALTER TABLE user_groups
    ADD COLUMN organizer_id BIGINT UNSIGNED NULL,
    ADD COLUMN event_id BIGINT UNSIGNED NULL,
    ADD COLUMN scope_id BIGINT UNSIGNED AS (COALESCE(organizer_id, 0)) STORED,
    DROP INDEX user_groups_name,
    ADD UNIQUE KEY user_groups_scope_name (scope_id, name),
    ADD CONSTRAINT user_groups_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id),
    ADD CONSTRAINT user_groups_event FOREIGN KEY (event_id) REFERENCES events (id) ON DELETE CASCADE;

-- The first organizer, its standard roles and the event rights of the starting group (names are user facing).
INSERT INTO organizers (id, name) VALUES (1, 'Mein Veranstalter');
INSERT INTO user_group_rights (group_id, right_name)
    SELECT g.id, r.right_name FROM user_groups g
    JOIN (SELECT 'events.view' AS right_name UNION SELECT 'events.manage' UNION SELECT 'orders.view'
          UNION SELECT 'payments.manage') r
    WHERE EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'users.manage')
      AND EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'settings.manage');
INSERT INTO user_groups (name, organizer_id) VALUES
    ('Inhaber', 1), ('Veranstaltungsleitung', 1), ('Buchhaltung', 1), ('Nur Lesen', 1);
INSERT INTO user_group_rights (group_id, right_name)
    SELECT g.id, r.right_name FROM user_groups g
    JOIN (SELECT 'Inhaber' AS role, 'events.view' AS right_name
          UNION SELECT 'Inhaber', 'events.manage' UNION SELECT 'Inhaber', 'orders.view'
          UNION SELECT 'Inhaber', 'payments.manage'
          UNION SELECT 'Veranstaltungsleitung', 'events.view' UNION SELECT 'Veranstaltungsleitung', 'events.manage'
          UNION SELECT 'Veranstaltungsleitung', 'orders.view'
          UNION SELECT 'Buchhaltung', 'events.view' UNION SELECT 'Buchhaltung', 'orders.view'
          UNION SELECT 'Buchhaltung', 'payments.manage'
          UNION SELECT 'Nur Lesen', 'events.view') r ON r.role = g.name
    WHERE g.organizer_id = 1;
