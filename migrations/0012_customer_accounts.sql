-- Buyer accounts per organizer, companies with several members, customer groups with own prices. Only adds to the
-- schema; the program before ignores all of it. Personal data is stored encrypted, addresses are found by the same
-- keyed hash as on orders.

CREATE TABLE customer_groups (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    name         VARCHAR(64) NOT NULL,
    UNIQUE KEY customer_groups_name (organizer_id, name),
    CONSTRAINT customer_groups_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE group_prices (
    group_id       BIGINT UNSIGNED NOT NULL,
    ticket_type_id BIGINT UNSIGNED NOT NULL,
    price_cents    BIGINT UNSIGNED NOT NULL,
    PRIMARY KEY (group_id, ticket_type_id),
    CONSTRAINT group_prices_group FOREIGN KEY (group_id) REFERENCES customer_groups (id) ON DELETE CASCADE,
    CONSTRAINT group_prices_ticket FOREIGN KEY (ticket_type_id) REFERENCES ticket_types (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- `verified_at` is NULL while only the organizer or a company has named the address and nobody has signed in.
CREATE TABLE customers (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    email        VARBINARY(600) NOT NULL,
    email_lookup BINARY(32) NOT NULL,
    profile      VARBINARY(3000) NULL,
    newsletter   BOOLEAN NOT NULL DEFAULT FALSE,
    group_id     BIGINT UNSIGNED NULL,
    verified_at  DATETIME NULL,
    created_at   DATETIME NOT NULL,
    UNIQUE KEY customers_address (organizer_id, email_lookup),
    CONSTRAINT customers_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id),
    CONSTRAINT customers_group FOREIGN KEY (group_id) REFERENCES customer_groups (id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- One sign-in mail: the link and the code, both used up together. `request` binds the code to the browser that asked.
CREATE TABLE customer_logins (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    request_hash CHAR(64) CHARACTER SET ascii NOT NULL,
    token_hash   CHAR(64) CHARACTER SET ascii NOT NULL,
    code_hash    CHAR(64) CHARACTER SET ascii NOT NULL,
    email        VARBINARY(600) NOT NULL,
    email_lookup BINARY(32) NOT NULL,
    attempts     INT UNSIGNED NOT NULL DEFAULT 0,
    expires_at   DATETIME NOT NULL,
    UNIQUE KEY customer_logins_token (token_hash),
    UNIQUE KEY customer_logins_request (request_hash),
    KEY customer_logins_address (organizer_id, email_lookup),
    KEY customer_logins_due (expires_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE customer_sessions (
    token_hash   CHAR(64) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    customer_id  BIGINT UNSIGNED NOT NULL,
    csrf         VARCHAR(64) CHARACTER SET ascii NOT NULL,
    signed_in_at DATETIME NOT NULL,
    last_seen    DATETIME NOT NULL,
    expires_at   DATETIME NOT NULL,
    KEY customer_sessions_customer (customer_id),
    CONSTRAINT customer_sessions_owner FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Like `passkeys` and `passkey_challenges`, for buyers.
CREATE TABLE customer_passkeys (
    id              BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    customer_id     BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(100) NOT NULL,
    credential_hash CHAR(64) CHARACTER SET ascii NOT NULL,
    credential_id   VARCHAR(1400) CHARACTER SET ascii NOT NULL,
    public_key      VARBINARY(200) NOT NULL,
    sign_count      INT UNSIGNED NOT NULL DEFAULT 0,
    created_at      DATETIME NOT NULL,
    last_used_at    DATETIME NULL,
    UNIQUE KEY customer_passkeys_credential (credential_hash),
    KEY customer_passkeys_owner (customer_id),
    CONSTRAINT customer_passkeys_owner_fk FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE customer_passkey_challenges (
    challenge_hash CHAR(64) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    customer_id    BIGINT UNSIGNED NULL,
    expires_at     DATETIME NOT NULL,
    KEY customer_passkey_challenges_due (expires_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- `profile` (encrypted) is the company's name and billing address.
CREATE TABLE companies (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    profile      VARBINARY(3000) NOT NULL,
    created_at   DATETIME NOT NULL,
    CONSTRAINT companies_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- role: admin, member, or invited (not yet accepted).
CREATE TABLE company_members (
    company_id  BIGINT UNSIGNED NOT NULL,
    customer_id BIGINT UNSIGNED NOT NULL,
    role        VARCHAR(8) CHARACTER SET ascii NOT NULL,
    PRIMARY KEY (company_id, customer_id),
    KEY company_members_customer (customer_id),
    CONSTRAINT company_members_company FOREIGN KEY (company_id) REFERENCES companies (id) ON DELETE CASCADE,
    CONSTRAINT company_members_customer_fk FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Set on orders placed for a company: all its members see them.
ALTER TABLE orders
    ADD COLUMN company_id BIGINT UNSIGNED NULL,
    ADD KEY orders_company (company_id);

-- The new right for the roles that already manage an organizer.
INSERT INTO user_group_rights (group_id, right_name)
    SELECT g.id, 'customers.manage' FROM user_groups g
    WHERE (g.organizer_id IS NOT NULL AND g.name = 'Inhaber')
       OR (g.organizer_id IS NULL
           AND EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'users.manage')
           AND EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'settings.manage'));
