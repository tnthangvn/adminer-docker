CREATE TABLE customer (
    region varchar(10) NOT NULL,
    code int NOT NULL,
    name varchar(50) CHARACTER SET latin1 COLLATE latin1_bin DEFAULT 'a\\b ''c'' "d"' COMMENT 'Tên\n''khách'' \\',
    PRIMARY KEY (region, code)
) COMMENT = 'Khách ''hàng''\nthứ \\ hai';
CREATE TABLE `order ``item```` "x"` (
    id bigint unsigned NOT NULL AUTO_INCREMENT,
    customer_region varchar(10),
    customer_code int,
    parent_id bigint unsigned,
    note text NOT NULL,
    price decimal(10,2) unsigned DEFAULT 1.50,
    qty int NOT NULL DEFAULT -5,
    total decimal(20,2) GENERATED ALWAYS AS (price * qty) STORED,
    twice int AS (qty * 2) VIRTUAL,
    state enum('mới','it''s','a,b','c)') NOT NULL DEFAULT 'it''s',
    tags set('x','y') DEFAULT 'x,y',
    flag tinyint(1) NOT NULL DEFAULT 1,
    bits bit(4) DEFAULT b'0101',
    token varchar(36) DEFAULT (uuid()),
    sum_of int DEFAULT (1 + 2),
    made timestamp(3) NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    day date DEFAULT '2026-01-02',
    body json,
    spot point NOT NULL,
    raw varbinary(20) DEFAULT 'ab',
    PRIMARY KEY (id),
    UNIQUE KEY `Mã, (số)` (customer_code, qty DESC),
    KEY note_start (note(10)) COMMENT 'Chú ''thích''',
    FULLTEXT KEY note_words (note),
    SPATIAL KEY spot_area (spot),
    KEY parent (parent_id),
    CONSTRAINT item_customer FOREIGN KEY (customer_region, customer_code) REFERENCES customer (region, code)
        ON DELETE CASCADE,
    CONSTRAINT item_parent FOREIGN KEY (parent_id) REFERENCES `order ``item```` "x"` (id)
        ON DELETE SET NULL ON UPDATE CASCADE,
    CONSTRAINT positive CHECK (qty <> 0 AND note <> 'a)b''')
) COMMENT = 'Dòng';
CREATE TABLE audit (id int, what varchar(20));
CREATE TRIGGER first_touch BEFORE INSERT ON `order ``item```` "x"` FOR EACH ROW SET NEW.note = concat(NEW.note, ';');
CREATE TRIGGER audit_touch AFTER INSERT ON `order ``item```` "x"` FOR EACH ROW BEGIN
    -- Ghi lại; hai câu
    INSERT INTO audit VALUES (NEW.id, 'a;b');
    INSERT INTO audit VALUES (NEW.id, "c");
END;
CREATE TABLE sale (id int NOT NULL, day date NOT NULL, PRIMARY KEY (id, day))
    PARTITION BY RANGE (year(day)) SUBPARTITION BY HASH (id) SUBPARTITIONS 2
    (PARTITION p2026 VALUES LESS THAN (2027), PARTITION other VALUES LESS THAN MAXVALUE);
CREATE VIEW item_view AS SELECT i.id, c.name FROM `order ``item```` "x"` i
    LEFT JOIN customer c ON c.code = i.customer_code WHERE i.note <> 'x''y';
