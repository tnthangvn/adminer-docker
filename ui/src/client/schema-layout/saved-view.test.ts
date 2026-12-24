import { beforeEach, expect, test } from "vitest";
import { readSavedView, writeSavedView } from "@/client/schema-layout/saved-view";

const PLACE = { x: 1, y: 2, k: 0.5, width: 300, height: 200 };
const NOTHING = { allColumns: false, showShared: false, place: null };

beforeEach(() => localStorage.clear());

test("keeps each schema apart and changes only what is given", () => {
  writeSavedView("here/a", { place: PLACE });
  writeSavedView("here/a", { allColumns: true });
  expect(readSavedView("here/a")).toEqual({ allColumns: true, showShared: false, place: PLACE });
  expect(readSavedView("here/b")).toEqual(NOTHING);
});

test("starts over when what was saved is damaged", () => {
  for (const damaged of ["{", "null", '{"place":{"x":1}}', '{"place":{"x":1,"y":2,"k":0,"width":3,"height":4}}']) {
    localStorage.setItem("schemaView:here/a", damaged);
    expect(readSavedView("here/a")).toEqual(NOTHING);
  }
});
