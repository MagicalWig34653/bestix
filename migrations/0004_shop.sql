-- The public shop: own domain and legal links per organizer, newsletter consent per order, and the used tasks of
-- the bot protection. Only adds to the schema.

ALTER TABLE organizers
    -- Host name without scheme and port; NULL while the shop has no domain of its own.
    ADD COLUMN shop_domain VARCHAR(253) CHARACTER SET ascii NULL,
    ADD COLUMN imprint_url VARCHAR(500) NOT NULL DEFAULT '',
    ADD COLUMN privacy_url VARCHAR(500) NOT NULL DEFAULT '',
    ADD UNIQUE KEY organizers_shop_domain (shop_domain);

ALTER TABLE orders
    ADD COLUMN newsletter BOOLEAN NOT NULL DEFAULT FALSE;

-- One row per order placed in the shop: a solved task counts once, and one address only so often. `client` is a
-- hash of the buyer's network; rows are removed after a quarter of an hour.
CREATE TABLE shop_challenges (
    id      CHAR(64) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    client  CHAR(64) CHARACTER SET ascii NOT NULL,
    used_at DATETIME NOT NULL,
    KEY shop_challenges_client (client, used_at),
    KEY shop_challenges_age (used_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
