import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import { defineConfig, globalIgnores } from "eslint/config";
import tseslint from "typescript-eslint";

const forbidLayers = (...layers) =>
  layers.map((layer) => ({
    regex: `^(@/ui|\\.{1,2}(/\\.\\.)*)/${layer}(/|$)`,
    message: `This layer must not import from ${layer}.`,
  }));

const forbidPages = { regex: "^(@|\\.{1,2}(/\\.\\.)*)/pages(/|$)", message: "Only the app entry imports pages." };

const forbidData = [
  {
    regex: "^(@|\\.{1,2}(/\\.\\.)*)/client/(?!api/generated/model(/|$))",
    message: "This layer only takes props. Types from @/client/api/generated/model are allowed.",
  },
  { regex: "^@tanstack/react-query$", message: "This layer only takes props." },
];

const layer = (name, patterns) => ({
  files: [`src/ui/${name}/**`],
  ignores: ["**/*.test.{ts,tsx}"],
  rules: { "no-restricted-imports": ["error", { patterns: [forbidPages, ...patterns] }] },
});

export default defineConfig([
  globalIgnores(["dist", "src/client/api/generated"]),
  js.configs.recommended,
  tseslint.configs.recommended,
  reactHooks.configs.flat.recommended,
  { rules: { "react-hooks/incompatible-library": "off" } },
  {
    files: ["public/**/*.js"],
    languageOptions: { globals: { document: "readonly", localStorage: "readonly", matchMedia: "readonly" } },
  },
  layer("primitives", [...forbidLayers("molecules", "organisms", "templates"), ...forbidData]),
  layer("molecules", [...forbidLayers("organisms", "templates"), ...forbidData]),
  layer("organisms", forbidLayers("templates")),
  layer("templates", forbidData),
  {
    files: ["src/client/**"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            forbidPages,
            { regex: "^(@|\\.{1,2}(/\\.\\.)*)/ui(/|$)", message: "Client code must not import UI." },
          ],
        },
      ],
    },
  },
]);
