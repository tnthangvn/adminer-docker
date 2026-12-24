import { afterEach, beforeEach, expect, test, vi } from "vitest";

const fetchMock = vi.fn<typeof fetch>();
vi.stubGlobal("fetch", fetchMock);

async function openTab(url: string) {
  vi.resetModules();
  history.replaceState(null, "", url);
  const token = await import("@/client/access-token");
  const { request } = await import("@/client/api/request");
  return { ...token, request };
}

beforeEach(() => {
  fetchMock.mockReset().mockImplementation(async () => new Response("{}"));
  localStorage.clear();
  sessionStorage.clear();
});

afterEach(() => vi.restoreAllMocks());

test("takes the token out of the address bar and keeps the page", async () => {
  const { captureAccessToken, readAccessToken } = await openTab("/c/k1/shop?x=1#token=secret-1");
  expect(captureAccessToken()).toBe(true);
  expect(location.pathname + location.search + location.hash).toBe("/c/k1/shop?x=1");
  expect(readAccessToken()).toBe("secret-1");
});

test("a reload and a new tab still have the token", async () => {
  (await openTab("/#token=secret-1")).captureAccessToken();
  expect((await openTab("/")).readAccessToken()).toBe("secret-1");
  sessionStorage.clear();
  expect((await openTab("/")).readAccessToken()).toBe("secret-1");
});

test("a new link replaces the old token", async () => {
  (await openTab("/#token=old")).captureAccessToken();
  const tab = await openTab("/#token=new");
  tab.captureAccessToken();
  expect(tab.readAccessToken()).toBe("new");
  expect(localStorage.getItem("accessToken")).toBe("new");
});

test("leaves the address alone when there is no token", async () => {
  const { captureAccessToken, readAccessToken } = await openTab("/#other");
  expect(captureAccessToken()).toBe(false);
  expect(location.hash).toBe("#other");
  expect(readAccessToken()).toBeNull();
});

test("still works in this tab when the browser blocks storage", async () => {
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new DOMException("blocked");
  });
  const { captureAccessToken, readAccessToken } = await openTab("/#token=secret-1");
  captureAccessToken();
  expect(readAccessToken()).toBe("secret-1");
});

test("every request carries the token in a header, never in the URL", async () => {
  const { captureAccessToken, request } = await openTab("/#token=secret-1");
  captureAccessToken();
  await request("/api/health", { method: "GET" });
  const [url, options] = fetchMock.mock.calls[0]!;
  expect(url).toBe("/api/health");
  expect(new Headers(options?.headers).get("Authorization")).toBe("Bearer secret-1");
});
