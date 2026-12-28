import { describe, expect, it, vi } from "vitest";
import { mayBeArchive, readStart } from "@/client/transfer/archive-file";

describe("mayBeArchive", () => {
  it.each([
    ["a.sql", "select 1", false],
    ["a.sql", "PGDMP\x01", true],
    ["a.sql", "", false],
    ["a.dump", "select 1", true],
    ["a.BACKUP", "", true],
  ])("looks at the name and the start of %s with %j", async (name, content, expected) => {
    expect(await mayBeArchive(new File([content], name))).toBe(expected);
  });

  it("asks about every packed file", async () => {
    expect(await mayBeArchive(new File([new Uint8Array([0x1f, 0x8b, 8])], "a.sql.gz"))).toBe(true);
  });
});

describe("readStart", () => {
  const file = new File([new Uint8Array(5 * 1024 ** 2)], "a.dump");

  it("reads a longer part only when the first one was too short", async () => {
    const read = vi.fn(async ({ size }: Blob) => ({ complete: size === file.size }));
    expect(await readStart(file, read)).toEqual({ complete: true });
    expect(read.mock.calls.map(([part]) => part.size)).toEqual([4 * 1024 ** 2, file.size]);
  });

  it("does not read a small or a different file twice", async () => {
    const small = vi.fn(async () => ({ complete: false }));
    await readStart(new File(["PGDMP"], "a.dump"), small);
    expect(small).toHaveBeenCalledOnce();
    const text = vi.fn(async () => null);
    expect(await readStart(file, text)).toBeNull();
    expect(text).toHaveBeenCalledOnce();
  });
});
