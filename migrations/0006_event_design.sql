-- Each event is printed on its own paper and holed with its own punch.
ALTER TABLE events
    ADD COLUMN paper VARCHAR(8) CHARACTER SET ascii NOT NULL DEFAULT 'mint',
    ADD COLUMN punch VARCHAR(8) CHARACTER SET ascii NOT NULL DEFAULT 'star';

UPDATE events SET
    paper = ELT(1 + MOD(id, 4), 'mint', 'yellow', 'rose', 'blue'),
    punch = ELT(1 + MOD(id, 6), 'star', 'moon', 'leaf', 'heart', 'drop', 'bolt');
