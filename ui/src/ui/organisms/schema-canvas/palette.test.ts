import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { LINE_COLOURS } from "@/client/schema-layout/colours";

type Three = [number, number, number];

const css = ["src/index.css", "src/ui/organisms/schema-canvas/schema-canvas.css"].map((file) =>
  readFileSync(file, "utf8"),
);

function variables(selector: string): Map<string, string> {
  const blocks = css.flatMap((text) =>
    [...text.matchAll(/^(\S+) \{\n([^}]*)\}/gm)].filter((block) => block[1] === selector),
  );
  return new Map(
    blocks.flatMap((block) => [...block[2]!.matchAll(/--([\w-]+): (#\w{6});/g)].map((m) => [m[1]!, m[2]!])),
  );
}

const linear = (hex: string) =>
  [1, 3, 5].map((i) => {
    const value = parseInt(hex.slice(i, i + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  }) as Three;

const times = (rows: Three[], [a, b, c]: Three) => rows.map(([x, y, z]) => x * a + y * b + z * c) as Three;

function oklab(rgb: Three): Three {
  const cones = times(
    [
      [0.4122214708, 0.5363325363, 0.0514459929],
      [0.2119034982, 0.6806995451, 0.1073969566],
      [0.0883024619, 0.2817188376, 0.6299787005],
    ],
    rgb,
  ).map((value) => Math.cbrt(Math.max(0, value))) as Three;
  return times(
    [
      [0.2104542553, 0.793617785, -0.0040720468],
      [1.9779984951, -2.428592205, 0.4505937099],
      [0.0259040371, 0.7827717662, -0.808675766],
    ],
    cones,
  );
}

const SEEN_BY: Record<string, Three[]> = {
  protanopia: [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
  ],
  deuteranopia: [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.01182, 0.04294, 0.968881],
  ],
};

const apart = (a: Three, b: Three) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const closest = (colours: Three[]) =>
  Math.min(...colours.flatMap((one, i) => colours.slice(i + 1).map((two) => apart(one, two))));

function contrast(a: string, b: string): number {
  const [light, dark] = [a, b]
    .map((hex) => times([[0.2126, 0.7152, 0.0722]], linear(hex))[0] + 0.05)
    .toSorted((x, y) => y - x) as [number, number];
  return light / dark;
}

describe.each([":root", ".dark"])("line colours in %s", (selector) => {
  const all = variables(selector);
  const lines = Array.from({ length: LINE_COLOURS }, (_, i) => all.get(`line-${i + 1}`)!);

  it("stand out from every background", () => {
    for (const line of lines) {
      for (const background of ["ink", "panel", "raise"]) {
        expect(contrast(line, all.get(background)!), `${line} on ${background}`).toBeGreaterThanOrEqual(3);
      }
    }
  });

  it("differ from each other and from the colour of a selection", () => {
    expect(closest(lines.map((line) => oklab(linear(line))))).toBeGreaterThan(0.09);
    const selection = oklab(linear(all.get("amber")!));
    for (const line of lines) expect(apart(oklab(linear(line)), selection), line).toBeGreaterThan(0.09);
  });

  it.each(Object.keys(SEEN_BY))("stay apart with %s", (kind) => {
    const seen = lines.map((line) => oklab(times(SEEN_BY[kind]!, linear(line))));
    expect(closest(seen)).toBeGreaterThan(0.04);
  });
});
