import { afterEach, expect, test, vi } from "vitest";
import type { ExportRequest } from "@/client/api/generated/model";
import { datedExportFileName, exportFileName } from "@/client/transfer/export-file-name";
import { openTarget } from "@/client/transfer/save-file";

const table = (name: string) => ({ name, structure: true, data: true });
const request = (values: Partial<ExportRequest>): ExportRequest => ({
  scope: { schema: "public", everything: true },
  format: "sql",
  gzip: false,
  dropExisting: false,
  ...values,
});

afterEach(() => vi.unstubAllGlobals());

const pressedAt = new Date(2026, 11, 28, 9, 27);

test("names the rows of one table after the table", () => {
  const one = { schema: "public", tables: [table("orders")] };
  expect(exportFileName(request({ scope: one, format: "csv" }))).toBe("orders.csv");
  expect(exportFileName(request({ scope: one, gzip: true }))).toBe("orders.sql.gz");
});

test("names an export after the database and the local time", () => {
  expect(datedExportFileName(request({}), "hrm", pressedAt)).toBe("hrm-202612280927.sql");
  expect(datedExportFileName(request({}), "hrm", new Date(2027, 0, 3, 4, 5))).toBe("hrm-202701030405.sql");
  expect(datedExportFileName(request({}), "hrm", new Date(2027, 0, 3, 16, 5))).toBe("hrm-202701031605.sql");
});

test("gives a dated export the ending of what is in it", () => {
  const name = (values: Partial<ExportRequest>) => datedExportFileName(request(values), "hrm", pressedAt);
  const one = { schema: "public", tables: [table("staff")] };
  const two = { schema: "public", tables: [table("a"), table("b")] };
  expect(name({ gzip: true })).toBe("hrm-202612280927.sql.gz");
  expect(name({ format: "csv" })).toBe("hrm-202612280927.zip");
  expect(name({ format: "csv", gzip: true })).toBe("hrm-202612280927.zip");
  expect(name({ scope: one, format: "csv" })).toBe("hrm-202612280927.csv");
  expect(name({ scope: one, format: "tsv", gzip: true })).toBe("hrm-202612280927.tsv.gz");
  expect(name({ scope: two })).toBe("hrm-202612280927.sql");
  expect(name({ scope: two, format: "json" })).toBe("hrm-202612280927.zip");
  expect(name({ scope: { schema: "public", wholeDatabase: true }, format: "dump" })).toBe("hrm-202612280927.dump");
  expect(name({ scope: two, format: "dump" })).toBe("hrm-202612280927.dump");
});

test("replaces what a file name cannot hold", () => {
  expect(datedExportFileName(request({}), "a/b:c", pressedAt)).toBe("a_b_c-202612280927.sql");
  const one = { schema: "public", tables: [table("a/b:c")] };
  expect(exportFileName(request({ scope: one, format: "tsv" }))).toBe("a_b_c.tsv");
});

function pick(size: number) {
  const writable = { write: vi.fn(async () => {}), close: vi.fn(async () => {}), abort: vi.fn(async () => {}) };
  const file = {
    name: "chosen.sql",
    getFile: async () => ({ size }),
    createWritable: async () => writable,
    remove: vi.fn(async () => {}),
  };
  vi.stubGlobal(
    "showSaveFilePicker",
    vi.fn(async () => file),
  );
  return { writable, file };
}

test("deletes an unfinished new file but keeps a file that was there before", async () => {
  const fresh = pick(0);
  await (await openTarget("public.sql"))?.discard();
  expect(fresh.writable.abort).toHaveBeenCalledOnce();
  expect(fresh.file.remove).toHaveBeenCalledOnce();

  const existing = pick(10);
  await (await openTarget("public.sql"))?.discard();
  expect(existing.writable.abort).toHaveBeenCalledOnce();
  expect(existing.file.remove).not.toHaveBeenCalled();
});

test("opens the save window in Downloads, and without it where the browser refuses that", async () => {
  const { file } = pick(0);
  const picker = vi.fn<(options: object) => Promise<typeof file>>(async () => file);
  vi.stubGlobal("showSaveFilePicker", picker);
  await openTarget("hrm.sql");
  expect(picker.mock.calls).toEqual([[{ suggestedName: "hrm.sql", startIn: "downloads" }]]);

  picker.mockClear();
  picker.mockRejectedValueOnce(new TypeError("startIn"));
  expect((await openTarget("hrm.sql"))?.name).toBe("chosen.sql");
  expect(picker.mock.calls).toEqual([
    [{ suggestedName: "hrm.sql", startIn: "downloads" }],
    [{ suggestedName: "hrm.sql" }],
  ]);
});

test("opens nothing when the save window is closed", async () => {
  vi.stubGlobal("showSaveFilePicker", async () => {
    throw new DOMException("", "AbortError");
  });
  expect(await openTarget("public.sql")).toBeNull();
});
