import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { storeAccessToken } from "@/client/access-token";
import { changeLocale } from "@/client/i18n";

const SYSTEMS = {
  postgresql: { server: "localhost:5432", path: "/c/k1/shop/public", shown: "localhost:5432" },
  sqlite: { server: "/srv/data/boats.db", path: "/c/k1/main/main", shown: "boats.db" },
  redis: { server: "localhost:6379", path: "/r/k1/0", shown: "localhost:6379" },
};

let system: keyof typeof SYSTEMS;
let methods: string[];

vi.stubGlobal("fetch", async (url: string, { method = "GET" }: RequestInit) => {
  methods.push(`${method} ${url}`);
  if (url === "/api/profiles") {
    return Response.json([
      { id: "p1", name: "staging", system: "postgresql", server: "s:5432", username: "ann", isOpen: true },
    ]);
  }
  if (url === "/api/connections/k1") {
    const capabilities = { sql: system !== "redis", keys: system === "redis" };
    return Response.json({ id: "k1", system, server: SYSTEMS[system].server, username: "ann", capabilities });
  }
  if (url.endsWith("/tables") || url.endsWith("/hosts")) return Response.json([]);
  if (url.endsWith("/graph")) return Response.json({ tables: [], foreignKeys: [] });
  if (url.endsWith("/keys/search")) return Response.json({ keys: [], cursor: null, scanned: 0 });
  return Response.json({ databases: [] });
});

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  storeAccessToken("token");
  await changeLocale("en");
  methods = [];
});

async function visit(name: keyof typeof SYSTEMS) {
  system = name;
  history.replaceState(null, "", SYSTEMS[name].path);
  render(<App />);
  const location = await screen.findByRole("group", { name: "Current location" });
  return within(location).findByRole("link", { name: `Choose another connection: ${SYSTEMS[name].shown}` });
}

test.each(["postgresql", "sqlite", "redis"] as const)("the %s header leads to the saved connections", async (name) => {
  const link = await visit(name);
  expect(link.getAttribute("href")).toBe("/");

  await userEvent.click(link);
  expect(await screen.findByRole("button", { name: /^staging/ })).toBeTruthy();
  expect(location.pathname).toBe("/");
  expect(methods.filter((call) => call.startsWith("DELETE"))).toEqual([]);

  history.back();
  expect(await screen.findByRole("group", { name: "Current location" })).toBeTruthy();
  expect(location.pathname).toBe(SYSTEMS[name].path);
});

test("the tooltip names the link, with the whole path of a file", async () => {
  expect((await visit("sqlite")).title).toBe("Choose another connection\n/srv/data/boats.db");
});

test("the link stays when the server name is hidden on a narrow screen", async () => {
  const link = await visit("postgresql");
  expect(within(link).getByText("localhost:5432").className).toContain("max-desktop:hidden");
  expect(link.className).not.toContain("hidden");
});
