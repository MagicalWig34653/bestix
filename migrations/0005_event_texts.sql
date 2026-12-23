-- What buyers read on the event page. Only adds to the schema; everything may stay empty.

ALTER TABLE events
    ADD COLUMN summary VARCHAR(200) NOT NULL DEFAULT '',
    ADD COLUMN description VARCHAR(2000) NOT NULL DEFAULT '',
    -- Local time at the venue, like starts_at.
    ADD COLUMN ends_at DATETIME NULL,
    -- Street of the venue; the venue's name stays in location.
    ADD COLUMN address VARCHAR(200) NOT NULL DEFAULT '';

ALTER TABLE ticket_types
    ADD COLUMN description VARCHAR(200) NOT NULL DEFAULT '';
