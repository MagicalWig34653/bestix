-- Assistants that connect with OAuth 2.1 (authorization code with PKCE, public clients). A connection is also a
-- row in `api_tokens`, so it is listed and revoked like an access key; that row carries the hash of a secret
-- nobody has, so an older program (rollback) lets no expired OAuth token in.
CREATE TABLE oauth_clients (
    id            CHAR(43) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    name          VARCHAR(64) NOT NULL,
    redirect_uris TEXT NOT NULL,
    created_at    DATETIME NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE oauth_codes (
    code_hash    CHAR(64) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    client_id    CHAR(43) CHARACTER SET ascii NOT NULL,
    user_id      BIGINT UNSIGNED NOT NULL,
    redirect_uri TEXT NOT NULL,
    challenge    CHAR(43) CHARACTER SET ascii NOT NULL,
    expires_at   DATETIME NOT NULL,
    CONSTRAINT oauth_codes_client FOREIGN KEY (client_id) REFERENCES oauth_clients (id) ON DELETE CASCADE,
    CONSTRAINT oauth_codes_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE oauth_grants (
    token_id              BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    client_id             CHAR(43) CHARACTER SET ascii NOT NULL,
    access_hash           CHAR(64) CHARACTER SET ascii NOT NULL,
    access_expires_at     DATETIME NOT NULL,
    refresh_hash          CHAR(64) CHARACTER SET ascii NOT NULL,
    previous_refresh_hash CHAR(64) CHARACTER SET ascii NULL,
    refresh_expires_at    DATETIME NOT NULL,
    UNIQUE KEY oauth_grants_access (access_hash),
    UNIQUE KEY oauth_grants_refresh (refresh_hash),
    KEY oauth_grants_previous (previous_refresh_hash),
    CONSTRAINT oauth_grants_token FOREIGN KEY (token_id) REFERENCES api_tokens (id) ON DELETE CASCADE,
    CONSTRAINT oauth_grants_client FOREIGN KEY (client_id) REFERENCES oauth_clients (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
