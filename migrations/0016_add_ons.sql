-- An add-on (an extra talk, a meal) is only sold to who has a normal ticket of the same event.
ALTER TABLE ticket_types ADD COLUMN add_on BOOLEAN NOT NULL DEFAULT FALSE;
