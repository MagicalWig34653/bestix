-- One designer for invoice, ticket and certificate: a design per organizer and document, own fonts, and the design
-- an invoice was written with. Only adds to the schema.

CREATE TABLE document_designs (
    organizer_id BIGINT UNSIGNED NOT NULL,
    kind         VARCHAR(16) CHARACTER SET ascii NOT NULL,
    design       TEXT NOT NULL,
    PRIMARY KEY (organizer_id, kind),
    CONSTRAINT document_designs_organizer FOREIGN KEY (organizer_id) REFERENCES organizers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- `removed`: taken off the list but still printed on issued invoices.
CREATE TABLE document_fonts (
    id           BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
    organizer_id BIGINT UNSIGNED NOT NULL,
    name         VARCHAR(100) NOT NULL,
    data         MEDIUMBLOB NOT NULL,
    removed      BOOLEAN NOT NULL DEFAULT FALSE,
    KEY document_fonts_organizer (organizer_id),
    CONSTRAINT document_fonts_owner FOREIGN KEY (organizer_id) REFERENCES organizers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- NULL: issued before there were designs.
ALTER TABLE invoices ADD COLUMN design TEXT NULL;

-- The new right for whoever administers everything and for the owners; the role "Gestaltung" for every organizer
-- (names are user facing).
INSERT INTO user_group_rights (group_id, right_name)
    SELECT g.id, 'design.manage' FROM user_groups g
    WHERE EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'events.manage')
      AND EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id AND x.right_name = 'payments.manage');
INSERT INTO user_groups (name, organizer_id)
    SELECT 'Gestaltung', o.id FROM organizers o
    WHERE NOT EXISTS (SELECT 1 FROM user_groups g WHERE g.organizer_id = o.id AND g.name = 'Gestaltung');
INSERT INTO user_group_rights (group_id, right_name)
    SELECT g.id, r.right_name FROM user_groups g
    JOIN (SELECT 'events.view' AS right_name UNION SELECT 'design.manage') r
    WHERE g.name = 'Gestaltung' AND g.organizer_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM user_group_rights x WHERE x.group_id = g.id);
