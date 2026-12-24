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
      override: {
        enumGenerationType: "const",
        fetch: { forceSuccessResponse: true, includeHttpResponseReturnType: false },
        query: { signal: true },
      },
    },
  },
});
