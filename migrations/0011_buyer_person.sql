-- A company order is invoiced to "company (person)"; a mail greets the person. Encrypted like the name, and NULL
-- where the name is the person's already. Only adds to the schema.
ALTER TABLE orders ADD COLUMN buyer_person VARBINARY(600) NULL;
