import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

vi.stubGlobal("matchMedia", (query: string) => ({
  matches: false,
  media: query,
  addListener: () => {},
  removeListener: () => {},
}));

afterEach(cleanup);
