import { expect, test } from "vitest";
import type { DatabaseOptions } from "@/client/api/generated/model";
import {
  chooseEncoding,
  chooseTemplate,
  collationsFor,
  defaultLocale,
  EMPTY_FORM,
  templateOf,
  toDraft,
} from "@/client/new-database/database-form";

const VIETNAMESE = { encoding: "UTF8", collation: "vi_VN.utf8", ctype: "vi_VN.utf8" };
const postgresql: DatabaseOptions = {
  names: [],
  ignoresCase: false,
  owners: ["ann"],
  defaultOwner: "ann",
  templates: [
    { name: "template0", ...VIETNAMESE },
    { name: "template1", ...VIETNAMESE },
    { name: "old", encoding: "LATIN1", collation: "C", ctype: "C" },
  ],
  defaultTemplate: "template1",
  encodings: ["LATIN1", "LATIN2", "UTF8"].map((name) => ({ name, defaultCollation: null })),
  defaultEncoding: "UTF8",
  collations: [
    { name: "C", encoding: null },
    { name: "en_US", encoding: "LATIN1" },
    { name: "vi_VN.utf8", encoding: "UTF8" },
  ],
  defaultCollation: "vi_VN.utf8",
};
const mysql: DatabaseOptions = {
  ...postgresql,
  templates: [],
  defaultTemplate: null,
  encodings: [
    { name: "latin1", defaultCollation: "latin1_swedish_ci" },
    { name: "utf8mb4", defaultCollation: "utf8mb4_0900_ai_ci" },
  ],
  defaultEncoding: "utf8mb4",
  collations: [
    { name: "latin1_bin", encoding: "latin1" },
    { name: "utf8mb4_bin", encoding: "utf8mb4" },
  ],
  defaultCollation: "utf8mb4_0900_ai_ci",
};
const shop = { ...EMPTY_FORM, name: "shop" };

test("sends only what was chosen, and the collation as the character type too", () => {
  const nothing = { owner: null, template: null, encoding: null, collation: null, ctype: null };
  expect(toDraft(shop, "postgresql")).toEqual({ name: "shop", ...nothing });
  const sorted = { ...shop, collation: "C" };
  expect(toDraft(sorted, "postgresql")).toMatchObject({ collation: "C", ctype: "C" });
  expect(toDraft({ ...sorted, ctype: "vi_VN.utf8" }, "postgresql").ctype).toBe("vi_VN.utf8");
  expect(toDraft(sorted, "mysql").ctype).toBeNull();
});

test("goes to template0 when the locale changes, and only then", () => {
  expect(templateOf(shop, postgresql)).toBe("template1");
  expect(templateOf({ ...shop, encoding: "LATIN1" }, postgresql)).toBe("template0");
  expect(templateOf({ ...shop, template: "old" }, postgresql)).toBe("old");
});

test("a copied template brings its own locale", () => {
  const chosen = { ...shop, encoding: "LATIN2", collation: "C", ctype: "C" };
  const copy = chooseTemplate(chosen, "old");
  expect(copy).toEqual({ ...shop, template: "old" });
  expect(defaultLocale(copy, postgresql)).toMatchObject({ encoding: "LATIN1", collation: "C" });
  expect(chooseTemplate(chosen, "template0")).toEqual({ ...chosen, template: "template0" });
});

test("offers the collations of the encoding, and leaves one that does not fit", () => {
  expect(collationsFor(shop, postgresql)).toEqual(["C", "vi_VN.utf8"]);
  const latin = chooseEncoding(shop, "LATIN1", postgresql);
  expect(latin).toMatchObject({ encoding: "LATIN1", collation: "C", ctype: "" });
  expect(collationsFor(latin, postgresql)).toEqual(["C", "en_US"]);
  const english = { ...latin, collation: "en_US", ctype: "en_US" };
  expect(chooseEncoding(english, "LATIN2", postgresql)).toMatchObject({ collation: "C", ctype: "" });
  expect(chooseEncoding(english, "", postgresql)).toMatchObject({ encoding: "", collation: "C", ctype: "" });
});

test("filters MySQL collations by character set and names its default", () => {
  expect(collationsFor(shop, mysql)).toEqual(["utf8mb4_bin"]);
  const latin = chooseEncoding({ ...shop, collation: "utf8mb4_bin" }, "latin1", mysql);
  expect(latin).toMatchObject({ encoding: "latin1", collation: "" });
  expect(collationsFor(latin, mysql)).toEqual(["latin1_bin"]);
  expect(defaultLocale(latin, mysql).collation).toBe("latin1_swedish_ci");
  expect(defaultLocale(shop, mysql).collation).toBe("utf8mb4_0900_ai_ci");
});
