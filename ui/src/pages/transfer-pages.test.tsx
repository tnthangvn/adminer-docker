import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterAll, afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "@/app";
import { storeAccessToken } from "@/client/access-token";
import { changeLocale } from "@/client/i18n";

const ROOT = "/api/connections/k1";
const DATABASE = `${ROOT}/databases/shop`;
const user = userEvent.setup({ applyAccept: false });
const tables = [
  { name: "box", kind: "table" },
  { name: "all_boxes", kind: "view" },
];

let exported: { body: unknown; signal?: AbortSignal | null }[];
let archive: () => Response;
let leftOut: (scope: unknown) => Response;
let download: () => Response | Promise<Response>;
let connection: { system: string; server: string };
const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
vi.stubGlobal(
  "URL",
  Object.assign(URL, { createObjectURL: vi.fn<(file: Blob) => string>(() => "blob:file"), revokeObjectURL: vi.fn() }),
);

vi.stubGlobal("fetch", async (url: string, { body, signal }: RequestInit) => {
  if (url === `${DATABASE}/export` || url === `${ROOT}/databases/main/export`) {
    exported.push({ body: JSON.parse(String(body)), signal });
    return download();
  }
  if (url === `${DATABASE}/archive`) return archive();
  if (url === `${DATABASE}/export/left-out`) return leftOut(JSON.parse(String(body)));
  const answers: Record<string, unknown> = {
    [ROOT]: {
      id: "k1",
      ...connection,
      username: "ann",
      capabilities: { sql: true, keys: false, dump: connection.system === "postgresql" },
    },
    [`${ROOT}/databases/main/schemas/main/tables`]: tables,
    [`${DATABASE}/schemas/public/tables`]: tables,
    [`${DATABASE}/schemas/public/graph`]: { tables: [], foreignKeys: [] },
  };
  return Response.json(answers[url] ?? {});
});

class FakeUpload {
  static last: FakeUpload;
  method = "";
  url = "";
  headers: Record<string, string> = {};
  body?: Blob;
  status = 0;
  responseText = "";
  isAborted = false;
  upload: { onprogress?: (event: { loaded: number }) => void } = {};
  onload = () => {};
  onerror = () => {};
  onabort = () => {};
  constructor() {
    FakeUpload.last = this;
  }
  open(method: string, url: string) {
    this.method = method;
    this.url = url;
  }
  setRequestHeader(name: string, value: string) {
    this.headers[name] = value;
  }
  send(body: Blob) {
    this.body = body;
  }
  abort() {
    this.isAborted = true;
    this.onabort();
  }
  answer(status: number, body: unknown) {
    this.status = status;
    this.responseText = JSON.stringify(body);
    this.onload();
  }
}
vi.stubGlobal("XMLHttpRequest", FakeUpload);

beforeEach(async () => {
  await changeLocale("en");
  storeAccessToken("secret");
  exported = [];
  connection = { system: "postgresql", server: "db" };
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 28, 9, 27));
  click.mockClear();
  vi.mocked(URL.createObjectURL).mockClear();
});
afterEach(() => vi.useRealTimers());
afterAll(() => vi.unstubAllGlobals());

async function open(page: string) {
  history.replaceState(null, "", `/c/k1/shop/public/${page}`);
  render(<App />);
  return screen.findByRole("heading", { name: page === "export" ? "Export public" : "Import into public" });
}

function stream(...steps: (string | Error)[]) {
  return new Response(
    new ReadableStream({
      pull(controller) {
        const step = steps.shift();
        if (step === undefined) controller.close();
        else if (step instanceof Error) controller.error(step);
        else controller.enqueue(new TextEncoder().encode(step));
      },
    }),
  );
}
const startExport = () => user.click(screen.getByRole("button", { name: "Export" }));

test("saves the whole schema as a file", async () => {
  download = () => stream("create ", "table");
  await open("export");
  vi.setSystemTime(new Date(2027, 0, 3, 4, 5));
  await startExport();
  expect(await screen.findByText("Saved shop-202701030405.sql, 12 B.")).toBeTruthy();
  expect(exported[0]?.body).toMatchObject({ scope: { schema: "public", everything: true }, format: "sql" });
  expect(click).toHaveBeenCalledOnce();
  expect(vi.mocked(URL.createObjectURL)).toHaveBeenCalledWith(expect.objectContaining({ size: 12 }));
  await user.click(screen.getByRole("button", { name: "Chosen tables" }));
  expect(screen.queryByText(/^Saved/)).toBeNull();
});

test.each([
  ["/srv/data/harbor.db", "harbor"],
  ["/srv/data/harbor.v2.SQLite3", "harbor.v2"],
  ["C:\\data\\harbor.sqlite", "harbor"],
  ["/srv/data/harbor.db3", "harbor"],
  ["/srv/data/harbor.data", "harbor.data"],
])("names a SQLite export after the file %s", async (server, name) => {
  connection = { system: "sqlite", server };
  download = () => stream("create table");
  history.replaceState(null, "", "/c/k1/main/main/export");
  render(<App />);
  await user.click(await screen.findByRole("button", { name: "Export" }));
  expect(await screen.findByText(`Saved ${name}-202612280927.sql, 12 B.`)).toBeTruthy();
});

test("an export cut off halfway fails and saves nothing", async () => {
  download = () => stream("create ", new TypeError("network error"));
  await open("export");
  await startExport();
  expect((await screen.findByRole("alert")).textContent).toContain("The export stopped partway");
  expect(screen.queryByText(/^Saved/)).toBeNull();
  expect(click).not.toHaveBeenCalled();
});

test("tells what a dump will not have before it is made", async () => {
  const other = () => ({ objects: ["publication news"], largeObjects: 0 });
  leftOut = vi.fn(() => Response.json(other()));
  await open("export");
  expect(leftOut).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "DUMP" }));
  const notes = await screen.findByRole("region", { name: "Not in this file" });
  await waitFor(() => expect(notes.textContent).toContain("publication news"));
  expect(notes.textContent).toContain("Owners, privileges");
  expect(leftOut).toHaveBeenLastCalledWith({ schema: "public", wholeDatabase: true });

  leftOut = () => Response.json({ objects: [], largeObjects: 2 });
  await user.click(screen.getByRole("button", { name: "Whole schema" }));
  await waitFor(() => expect(notes.textContent).toContain("2 large objects. Only an export"));
  expect(notes.textContent).not.toContain("publication news");

  leftOut = () => Response.json({ error: { code: "CONNECTION.LOST", message: "" } }, { status: 502 });
  await user.click(screen.getByRole("button", { name: "Chosen tables" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Could not check what else is left out.");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Export" }).disabled).toBe(false);
});

test("shows why an export was refused", async () => {
  download = () => Response.json({ error: { code: "TABLE.NOT_FOUND", message: null } }, { status: 404 });
  await open("export");
  await startExport();
  expect((await screen.findByRole("alert")).textContent).toContain("This table no longer exists.");
});

test("cancels an export without saving it", async () => {
  download = () =>
    new Response(
      new ReadableStream({
        start: (controller) =>
          exported[0]?.signal?.addEventListener("abort", () => controller.error(new DOMException("", "AbortError"))),
      }),
    );
  await open("export");
  await startExport();
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("button", { name: "Export" })).toBeTruthy();
  expect(exported[0]?.signal?.aborted).toBe(true);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(click).not.toHaveBeenCalled();
});

const file = new File(["insert into box values (1);"], "box.sql");
async function startImport(chosen: File) {
  await user.upload(await screen.findByLabelText("File to import"), chosen);
  await user.click(screen.getByRole("button", { name: "Import" }));
  await waitFor(() => expect(FakeUpload.last.body).toBe(chosen));
  return FakeUpload.last;
}

test("sends an SQL file with its progress and lists what failed", async () => {
  await open("import");
  const upload = await startImport(file);
  expect(upload.url).toBe(`${DATABASE}/import?schema=public&stopOnError=true&transaction=true&replace=false`);
  expect(upload.headers).toEqual({ "Content-Type": "application/octet-stream", Authorization: "Bearer secret" });
  act(() => upload.upload.onprogress?.({ loaded: 9 }));
  expect(screen.getByRole("progressbar").getAttribute("aria-valuetext")).toBe("9 B of 27 B");
  act(() =>
    upload.answer(200, {
      statements: 1,
      failed: 1,
      elapsedMs: 10,
      errors: [{ statement: 1, line: 1, message: "no box" }],
    }),
  );
  expect(await screen.findByText("Nothing was changed, because the import ran in one transaction.")).toBeTruthy();
  expect(screen.getByText("no box")).toBeTruthy();
  await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
  expect(screen.queryByText(/Nothing was changed/)).toBeNull();
  expect(screen.queryByText("no box")).toBeNull();
});

test("sends a CSV file to one table, never to a view", async () => {
  await open("import");
  const upload = await startImport(new File(["id\n1"], "box.csv"));
  expect(screen.queryByRole("option", { name: "all_boxes" })).toBeNull();
  expect(upload.url).toBe(`${DATABASE}/schemas/public/tables/box/import?format=csv&header=true&mode=insert`);
  act(() => upload.answer(422, { error: { code: "IMPORT.UNREADABLE", message: "line 2: too many values" } }));
  expect((await screen.findByRole("alert")).textContent).toContain("line 2: too many values");
});

test.each([
  [{ statements: 1200, saved: 1 }, "Ran 1,200 statements before it stopped. 1 statement was saved."],
  [{ statements: 1, saved: 0 }, "Ran 1 statement before it stopped. Nothing was saved."],
])("says how far an unreadable file came: %o", async (progress, text) => {
  await open("import");
  const upload = await startImport(file);
  act(() => upload.answer(422, { error: { code: "IMPORT.UNREADABLE", progress } }));
  expect((await screen.findByRole("alert")).textContent).toContain(text);
});

test("says what a cancelled import leaves behind", async () => {
  await open("import");
  await user.upload(await screen.findByLabelText("File to import"), file);
  await user.click(screen.getByRole("checkbox", { name: /In one transaction/ }));
  await user.click(screen.getByRole("button", { name: "Import" }));
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  expect(FakeUpload.last.isAborted).toBe(true);
  expect(await screen.findByText(/Statements that had already run keep their changes/)).toBeTruthy();
});

test("reads what is in a dump, replaces objects and keeps what was committed", async () => {
  const contents = { tables: 2, schemas: ["parts"], largeObjects: false, complete: true, database: "yard" };
  archive = () => Response.json({ archive: contents });
  await open("import");
  await user.upload(await screen.findByLabelText("File to import"), new File(["PGDMP"], "yard.dump"));
  expect(await screen.findByText("yard")).toBeTruthy();
  expect(screen.getByText(/into the database shop/)).toBeTruthy();
  await user.click(screen.getByRole("checkbox", { name: /Replace objects/ }));
  await user.click(screen.getByRole("button", { name: "Import" }));
  await waitFor(() => expect(FakeUpload.last.url).toMatch(/&transaction=true&replace=true$/));
  const errors = [{ statement: 9, line: 0, object: "SUBSCRIPTION news", message: "no publisher" }];
  const report = { contents, notes: [], committed: true };
  act(() => FakeUpload.last.answer(200, { statements: 9, failed: 1, elapsedMs: 10, errors, archive: report }));
  expect(await screen.findByText("SUBSCRIPTION news")).toBeTruthy();
  expect(screen.queryByText(/Nothing was changed/)).toBeNull();
});

test("turns down a file that is neither SQL nor a dump", async () => {
  archive = () => Response.json({ error: { code: "IMPORT.TAR_ARCHIVE" } }, { status: 422 });
  await open("import");
  await user.upload(await screen.findByLabelText("File to import"), new File(["toc.dat"], "yard.dump"));
  expect((await screen.findByRole("alert")).textContent).toContain("This is a .tar file");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Import" }).disabled).toBe(true);
});
