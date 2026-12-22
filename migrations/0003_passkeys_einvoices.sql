-- Passkeys, and what an organizer has to state on an invoice. Only adds to the schema.

CREATE TABLE passkeys (
    id              BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id         BIGINT UNSIGNED NOT NULL,
    name            VARCHAR(100) NOT NULL,
    -- SHA-256 of the credential id, for the lookup at sign-in.
    credential_hash CHAR(64) CHARACTER SET ascii NOT NULL,
    credential_id   VARCHAR(1400) CHARACTER SET ascii NOT NULL,
    -- SubjectPublicKeyInfo (DER), P-256.
    public_key      VARBINARY(200) NOT NULL,
    sign_count      INT UNSIGNED NOT NULL DEFAULT 0,
    created_at      DATETIME NOT NULL,
    last_used_at    DATETIME NULL,
    UNIQUE KEY passkeys_credential (credential_hash),
    KEY passkeys_user (user_id),
    CONSTRAINT passkeys_owner FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- Single use and short lived; shared by all replicas. user_id is NULL for a sign-in.
CREATE TABLE passkey_challenges (
    challenge_hash CHAR(64) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    user_id        BIGINT UNSIGNED NULL,
    expires_at     DATETIME NOT NULL,
    KEY passkey_challenges_due (expires_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

ALTER TABLE organizers
    ADD COLUMN postal_code   VARCHAR(12)  NOT NULL DEFAULT '',
    ADD COLUMN city          VARCHAR(100) NOT NULL DEFAULT '',
    ADD COLUMN contact_name  VARCHAR(100) NOT NULL DEFAULT '',
    ADD COLUMN contact_phone VARCHAR(40)  NOT NULL DEFAULT '',
    ADD COLUMN contact_email VARCHAR(254) NOT NULL DEFAULT '';
