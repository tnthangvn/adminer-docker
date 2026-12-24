import { afterEach, expect, test, vi } from "vitest";
import type { ExportRequest } from "@/client/api/generated/model";
import { exportFileName } from "@/client/transfer/export-file-name";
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

test("names the file like the server does", () => {
  expect(exportFileName(request({}))).toBe("public.sql");
  expect(exportFileName(request({}), "harbor.db")).toBe("harbor.db.sql");
  expect(exportFileName(request({ gzip: true }))).toBe("public.sql.gz");
  expect(exportFileName(request({ format: "csv" }))).toBe("public.zip");
  const one = { schema: "public", tables: [table("a/b:c")] };
  expect(exportFileName(request({ scope: one, format: "tsv" }))).toBe("a_b_c.tsv");
  const two = { schema: "public", tables: [table("a"), table("b")] };
  expect(exportFileName(request({ scope: two }))).toBe("public.sql");
  expect(exportFileName(request({ scope: two, format: "json" }))).toBe("public.zip");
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

test("opens nothing when the save window is closed", async () => {
  vi.stubGlobal("showSaveFilePicker", async () => {
    throw new DOMException("", "AbortError");
  });
  expect(await openTarget("public.sql")).toBeNull();
});
