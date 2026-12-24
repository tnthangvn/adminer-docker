import { beforeEach, expect, test, vi } from "vitest";

const fetchMock = vi.fn<typeof fetch>();
vi.stubGlobal("fetch", fetchMock);

async function openLink(url: string) {
  vi.resetModules();
  history.replaceState(null, "", url);
  const { openSession } = await import("@/client/open-session");
  const { readAccessToken } = await import("@/client/access-token");
  return { changed: await openSession(), token: readAccessToken() };
}

beforeEach(() => {
  fetchMock.mockReset();
  localStorage.clear();
  sessionStorage.clear();
});

test("trades a one-time code for the token and removes it from the address bar", async () => {
  fetchMock.mockResolvedValue(new Response(JSON.stringify({ token: "secret-1" })));
  expect(await openLink("/#code=once")).toEqual({ changed: true, token: "secret-1" });
  expect(location.hash).toBe("");
  const [url, options] = fetchMock.mock.calls[0]!;
  expect([url, options?.method, options?.body]).toEqual(["/api/session", "POST", '{"code":"once"}']);
});

test("a used or expired code leaves no token and still opens the page", async () => {
  fetchMock.mockResolvedValue(new Response("{}", { status: 401 }));
  expect(await openLink("/#code=old")).toEqual({ changed: true, token: null });
  expect(location.hash).toBe("");
});

test("a link with the token needs no exchange", async () => {
  expect(await openLink("/#token=secret-1")).toEqual({ changed: true, token: "secret-1" });
  expect(fetchMock).not.toHaveBeenCalled();
});
