CREATE SCHEMA "Xưởng";
COMMENT ON SCHEMA "Xưởng" IS 'Mọi thứ';
SET search_path TO "Xưởng";
CREATE EXTENSION citext WITH SCHEMA "Xưởng";
CREATE EXTENSION cube WITH SCHEMA "Xưởng";
CREATE EXTENSION earthdistance WITH SCHEMA "Xưởng";

CREATE TYPE unused_state AS ENUM ('mở', 'it''s');
COMMENT ON TYPE unused_state IS 'Không bảng nào dùng';
CREATE DOMAIN unused_code AS citext COLLATE "C" DEFAULT 'x' NOT NULL
    CONSTRAINT "ngắn, 1" CHECK (length(VALUE) < 9);
COMMENT ON CONSTRAINT "ngắn, 1" ON DOMAIN unused_code IS 'Ngắn';
CREATE TYPE span AS RANGE (subtype = float8, subtype_diff = float8mi);
CREATE TYPE pair AS (a int, "b c" text COLLATE "C");
COMMENT ON COLUMN pair."b c" IS 'Phần hai';
CREATE COLLATION unused_order (provider = icu, locale = 'vi');
COMMENT ON COLLATION unused_order IS 'Tiếng Việt';
CREATE SEQUENCE alone AS smallint INCREMENT BY -3 MINVALUE -100 MAXVALUE 50 START WITH 5 CYCLE;
COMMENT ON SEQUENCE alone IS 'Đứng riêng';
SELECT nextval('alone'), nextval('alone');
CREATE SEQUENCE untouched;

CREATE TABLE z_part (id int PRIMARY KEY, name text, during span);
CREATE TYPE bundle AS (part z_part, amount int);
CREATE TABLE a_machine (
    id serial PRIMARY KEY,
    part z_part,
    spare z_part[],
    bundles bundle[],
    note citext
);
CREATE FUNCTION weight(z_part) RETURNS int LANGUAGE sql IMMUTABLE AS 'SELECT length($1.name)';
CREATE INDEX z_part_weight ON z_part (weight(z_part.*));
CREATE FUNCTION touch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.note := concat(NEW.note, '!');
    RETURN NEW;
END $$;
COMMENT ON FUNCTION touch() IS 'Dòng một
dòng hai';
CREATE TRIGGER machine_touch BEFORE INSERT ON a_machine FOR EACH ROW EXECUTE FUNCTION touch();
COMMENT ON TRIGGER machine_touch ON a_machine IS 'Chạm';
INSERT INTO z_part VALUES (1, 'bánh răng', span(1, 2.5)), (2, 'dây', NULL);
INSERT INTO a_machine (part, spare, bundles, note)
SELECT p, ARRAY[p, NULL], ARRAY[ROW(p, 3)::bundle], 'Máy' FROM z_part p;

CREATE FUNCTION add_length(int, text) RETURNS int LANGUAGE sql IMMUTABLE
    AS 'SELECT $1 + coalesce(length($2), 0)';
CREATE FUNCTION drop_length(int, text) RETURNS int LANGUAGE sql IMMUTABLE
    AS 'SELECT $1 - coalesce(length($2), 0)';
CREATE FUNCTION as_note(int) RETURNS text LANGUAGE sql IMMUTABLE AS $$ SELECT $1 || ' chữ' $$;
CREATE AGGREGATE total_length(text) (
    SFUNC = add_length, STYPE = int, FINALFUNC = as_note, INITCOND = '0',
    COMBINEFUNC = int4pl, PARALLEL = SAFE,
    MSFUNC = add_length, MINVFUNC = drop_length, MSTYPE = int, MFINALFUNC = as_note, MINITCOND = '0'
);
COMMENT ON AGGREGATE total_length(text) IS 'Tổng';
CREATE AGGREGATE rows_seen(*) (SFUNC = int8inc, STYPE = int8, INITCOND = '0');
COMMENT ON AGGREGATE rows_seen(*) IS 'Đếm';
CREATE AGGREGATE middle(float8 ORDER BY anyelement) (
    SFUNC = ordered_set_transition, STYPE = internal, FINALFUNC = percentile_disc_final,
    FINALFUNC_EXTRA
);

CREATE VIEW z_names AS SELECT id, name, during && span(0, 9) AS early FROM z_part;
CREATE FUNCTION early_names() RETURNS SETOF z_names LANGUAGE sql STABLE
    BEGIN ATOMIC SELECT id, name, early FROM z_names WHERE early; END;
CREATE VIEW a_summary AS SELECT total_length(name) AS total, rows_seen(*) FROM early_names();
CREATE MATERIALIZED VIEW a_counted AS SELECT total FROM a_summary;
CREATE FUNCTION counted_total(a_counted) RETURNS text LANGUAGE sql IMMUTABLE AS 'SELECT $1.total';
CREATE INDEX a_counted_total ON a_counted (counted_total(a_counted.*));
CREATE VIEW after_counted AS SELECT counted_total(c) AS total FROM a_counted c;
CREATE FUNCTION skip() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NULL; END';
CREATE TRIGGER names_skip INSTEAD OF INSERT ON z_names FOR EACH ROW EXECUTE FUNCTION skip();
CREATE PROCEDURE rename(INOUT part int, title text DEFAULT 'mới') LANGUAGE plpgsql AS $$
BEGIN
    UPDATE z_part SET name = title WHERE id = part;
END $$;
