import { afterEach, expect, test, vi } from "vitest";
import { writeClipboard } from "@/client/write-clipboard";

const TEXT = "một\n\thai  ";

function withoutClipboard(execCommand: () => boolean) {
  vi.stubGlobal("navigator", {});
  document.execCommand = execCommand;
}

afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(document, "execCommand");
});

test("uses the clipboard of the browser when there is one", async () => {
  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  await writeClipboard(TEXT);
  expect(writeText).toHaveBeenCalledWith(TEXT);
});

test("copies the exact text on a page opened over plain http", async () => {
  const setData = vi.fn();
  withoutClipboard(() => {
    const event = Object.assign(new Event("copy", { cancelable: true }), { clipboardData: { setData } });
    return !document.dispatchEvent(event);
  });
  await writeClipboard(TEXT);
  expect(setData).toHaveBeenCalledWith("text/plain", TEXT);
  expect(document.body.childElementCount).toBe(0);
});

test("fails when the browser refuses, or copies nothing", async () => {
  withoutClipboard(() => false);
  await expect(writeClipboard(TEXT)).rejects.toThrow();
  withoutClipboard(() => true);
  await expect(writeClipboard(TEXT)).rejects.toThrow();
  expect(document.body.childElementCount).toBe(0);
});
