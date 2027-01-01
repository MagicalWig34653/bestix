-- Which of a person's tiles take two places. Their order is the one in `tiles`. Only adds to the schema.
ALTER TABLE user_tiles ADD COLUMN wide VARCHAR(200) CHARACTER SET ascii NOT NULL DEFAULT '';
