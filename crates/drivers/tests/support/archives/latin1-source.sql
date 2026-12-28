SET client_encoding = 'UTF8';
CREATE TYPE "État" AS ENUM ('é', 'à');
CREATE TABLE "Café" (id int PRIMARY KEY, "prénom" text DEFAULT 'né', state "État");
COMMENT ON TABLE "Café" IS 'Où';
INSERT INTO "Café" VALUES (1, 'Zoé', 'é'), (2, 'Ã©', NULL);
