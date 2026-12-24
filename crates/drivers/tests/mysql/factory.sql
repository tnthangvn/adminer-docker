CREATE TABLE z_values (
    id int NOT NULL AUTO_INCREMENT PRIMARY KEY,
    big bigint unsigned, small tinyint, flag tinyint(1), padded int(6) zerofill,
    price decimal(30,10), ratio float, exact double, bits bit(10), wide bit(64),
    made timestamp(6) NULL, day date, at datetime(3), span time(2), born year,
    note text, old varchar(50) CHARACTER SET latin1, kind enum('a','it''s') , tags set('x','y'),
    body json, raw blob, fixed binary(4), spot geometry,
    twice int AS (small * 2) STORED
) DEFAULT CHARSET = utf8mb4;
SET sql_mode = 'NO_AUTO_VALUE_ON_ZERO';
INSERT INTO z_values (id, big, small, flag, padded, price, ratio, exact, bits, wide, made, day, at,
    span, born, note, old, kind, tags, body, raw, fixed, spot) VALUES
    (0, 18446744073709551615, -128, 1, 42, 12345678901234567890.0123456789, 0.1, 0.1, b'1000000001',
        0xFFFFFFFFFFFFFFFF, '2026-01-02 03:04:05.678901', '0000-00-00', '2026-00-00 00:00:00', '-838:59:58.12', 1901,
        'Dòng ''một''\r\n\t\\ "hai" 😀 \0 -- ; /* ', 'café', 'it''s', 'x,y',
        '{"a": [1, "\\u0001", "é"], "b": 1.50}', 0x00FF27225C0A, 'ab', ST_GeomFromText('POINT(1 2)', 4326)),
    (5, 0, 0, 0, 0, 0, 3.4028235e38, 1.7976931348623157e308, 0, 0, NULL, '9999-12-31', NULL,
        '00:00:00', 0, '', '', '', '', 'null', '', '', ST_GeomFromText('LINESTRING(0 0,1 1)')),
    (6, NULL, NULL, 7, NULL, -0.0000000001, 1.1754944e-38, -5e-324, NULL, NULL, NULL, NULL, NULL,
        NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
SET sql_mode = 'STRICT_ALL_TABLES';
CREATE TABLE log (id int AUTO_INCREMENT PRIMARY KEY, what varchar(100), child int,
    FOREIGN KEY (child) REFERENCES z_values (id)) DEFAULT CHARSET = utf8mb4;
INSERT INTO log (what, child) VALUES ('một', 0), ('hai', 5);
CREATE FUNCTION doubled(x int) RETURNS int DETERMINISTIC RETURN x * 2;
SET sql_mode = 'ANSI_QUOTES,NO_BACKSLASH_ESCAPES,PIPES_AS_CONCAT';
CREATE PROCEDURE "ghi ""lại"""(IN what varchar(50))
BEGIN
    -- hai câu; một dòng '
    DECLARE "biến" varchar(100) DEFAULT 'a\' || what;
    INSERT INTO log (what) VALUES ("biến");
    SELECT id, what FROM log ORDER BY id;
    SELECT count(*) AS n FROM log;
END;
CREATE TRIGGER second AFTER UPDATE ON log FOR EACH ROW SET @a = 'x\' || ';';
SET sql_mode = 'STRICT_ALL_TABLES';
CREATE TRIGGER first BEFORE UPDATE ON log FOR EACH ROW BEGIN
    SET NEW.what = concat(NEW.what, ';;');
END;
CREATE TRIGGER z_third AFTER UPDATE ON log FOR EACH ROW PRECEDES second SET @b = 1;
CREATE EVENT later ON SCHEDULE EVERY 1 YEAR STARTS '2037-01-01 00:00:00' ON COMPLETION PRESERVE DISABLE
    COMMENT 'Mỗi năm' DO BEGIN DELETE FROM log; DELETE FROM log; END;
CREATE VIEW z_last AS SELECT id, what FROM log WHERE what LIKE '%\\_%' OR what <> 'x''y';
CREATE VIEW m_middle AS SELECT l.id, doubled(l.id) AS twice FROM z_last l JOIN log g ON g.id = l.id;
CREATE VIEW a_first AS SELECT m.twice, v.note FROM m_middle m LEFT JOIN z_values v ON v.id = m.id;
