-- Reports: campaign links, each person's tiles and the weekly report. Only adds to the schema.

-- A link to an event in the shop; its code says which orders came through it. No cookie is involved.
CREATE TABLE campaign_links (
    id         BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    event_id   BIGINT UNSIGNED NOT NULL,
    name       VARCHAR(60) NOT NULL,
    code       VARCHAR(16) CHARACTER SET ascii NOT NULL,
    created_at DATETIME NOT NULL,
    UNIQUE KEY campaign_links_code (code),
    UNIQUE KEY campaign_links_name (event_id, name),
    CONSTRAINT campaign_links_event FOREIGN KEY (event_id) REFERENCES events (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

ALTER TABLE orders
    ADD COLUMN campaign_id BIGINT UNSIGNED NULL,
    ADD KEY orders_campaign (campaign_id);

-- Only for people who changed their choice.
CREATE TABLE user_tiles (
    user_id BIGINT UNSIGNED NOT NULL PRIMARY KEY,
    tiles   VARCHAR(200) CHARACTER SET ascii NOT NULL,
    CONSTRAINT user_tiles_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- A row means "on". `week` is the last one reported (year and week), `next_at` holds back other replicas.
CREATE TABLE report_subscriptions (
    user_id      BIGINT UNSIGNED NOT NULL,
    organizer_id BIGINT UNSIGNED NOT NULL,
    week         INT UNSIGNED NOT NULL,
    next_at      DATETIME NOT NULL,
    PRIMARY KEY (user_id, organizer_id),
    CONSTRAINT report_subscriptions_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT report_subscriptions_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
