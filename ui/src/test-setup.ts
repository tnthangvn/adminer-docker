import { cleanup, configure } from "@testing-library/react";
import { afterEach, vi } from "vitest";

vi.stubGlobal("matchMedia", (query: string) => ({
  matches: false,
  media: query,
  addListener: () => {},
  removeListener: () => {},
}));

afterEach(cleanup);
configure({ asyncUtilTimeout: 5_000 });

for (const [property, value] of [
  ["clientWidth", 4000],
  ["clientHeight", 800],
  ["offsetHeight", 32],
] as const) {
  Object.defineProperty(HTMLElement.prototype, property, { configurable: true, value });
}
