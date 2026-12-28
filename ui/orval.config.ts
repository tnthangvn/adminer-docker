import { defineConfig } from "orval";

export default defineConfig({
  adminerInstrument: {
    input: { target: "../docs/api.json" },
    output: {
      mode: "tags-split",
      target: "src/client/api/generated",
      schemas: "src/client/api/generated/model",
      client: "react-query",
      httpClient: "fetch",
      clean: true,
      urlEncodeParameters: true,
      override: {
        enumGenerationType: "const",
        mutator: { path: "src/client/api/request.ts", name: "request" },
        fetch: { forceSuccessResponse: true, includeHttpResponseReturnType: false },
        query: { signal: true },
        operations: Object.fromEntries(
          ["searchRows", "countRows", "getRow", "previewDatabase"].map((name) => [
            name,
            { query: { useQuery: true, useMutation: false, signal: true } },
          ]),
        ),
      },
    },
  },
});
