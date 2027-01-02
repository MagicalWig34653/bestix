-- A secret event is shown only to who has its link: NULL means public.
ALTER TABLE events ADD COLUMN access_code VARCHAR(32) NULL;

-- A lower price up to and including a day at the venue.
ALTER TABLE ticket_types
    ADD COLUMN early_price_cents BIGINT UNSIGNED NULL,
    ADD COLUMN early_until DATE NULL;
