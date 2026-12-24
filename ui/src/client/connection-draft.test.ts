import { expect, test } from "vitest";
import type { Profile } from "@/client/api/generated/model";
import {
  changeMethod,
  changeSystem,
  connectionInputOf,
  draftOf,
  isChanged,
  newDraft,
  problemsOf,
  profileInputOf,
  savedSecretsToKeep,
  secretsOf,
} from "@/client/connection-draft";

const profile: Profile = {
  id: "p1",
  name: "Staging",
  system: "postgresql",
  server: "localhost:5432",
  username: "app",
  database: null,
  ssh: { host: "staging", user: null, port: null, method: "password", path: null },
  savesPasswords: true,
  hasPassword: true,
  hasSshSecret: true,
  isOpen: false,
};
const saved = draftOf(profile);

test("an untouched profile is unchanged and leaves its passwords out", () => {
  expect(isChanged(saved, profile)).toBe(false);
  const { connection } = profileInputOf(saved, "Untitled");
  expect(connection).not.toHaveProperty("password");
  expect(connection.ssh).toEqual({ host: "staging", signIn: { method: "password" } });
  expect(secretsOf(saved)).toEqual({});
});

test("a new password is sent, an emptied one is sent as empty", () => {
  const typed = { ...saved, password: " new " };
  expect(isChanged(typed, profile)).toBe(true);
  expect(profileInputOf(typed, "").connection.password).toBe(" new ");
  expect(profileInputOf({ ...saved, password: "" }, "").connection.password).toBe("");
});

test("passwords stay out of a profile that must not save them, but still log in", () => {
  const typed = { ...saved, savePasswords: false, password: "a", sshSecret: "b" };
  expect(JSON.stringify(profileInputOf(typed, ""))).not.toMatch(/"password":"a"|"password":"b"/);
  expect(secretsOf(typed)).toEqual({ password: "a", sshSecret: "b" });
});

test("typing a password into a profile that never saves them is not a change to the profile", () => {
  const asking = { ...profile, savesPasswords: false, hasPassword: false, hasSshSecret: false };
  expect(isChanged({ ...draftOf(asking), password: "a" }, asking)).toBe(false);
});

test("turning off Save passwords uses the saved ones once more", () => {
  expect(savedSecretsToKeep({ ...saved, savePasswords: false }, profile)).toEqual(["password", "sshSecret"]);
  expect(savedSecretsToKeep(saved, profile)).toEqual([]);
});

test("a saved SSH secret belongs only to the sign-in method it was saved for", () => {
  const other = changeMethod(saved, "key", profile);
  expect(other.sshSecret).toBe("");
  expect(changeMethod(other, "password", profile).sshSecret).toBeNull();
});

test("each system keeps its own server, username and database, and no password moves along", () => {
  const mysql = { ...newDraft({ system: "mysql", server: "db", username: "root" }), database: "shop", password: "a" };
  const redis = changeSystem(mysql, "redis");
  expect(redis).toMatchObject({ system: "redis", server: "", username: "", database: "", password: "" });
  const back = changeSystem({ ...redis, server: "cache", username: "reader", password: "b" }, "mysql");
  expect(back).toMatchObject({ system: "mysql", server: "db", username: "root", database: "shop", password: "" });
  expect(changeSystem(back, "redis")).toMatchObject({ server: "cache", username: "reader", password: "" });
});

test("a saved password belongs only to the system it was saved for", () => {
  const other = changeSystem(saved, "redis", profile);
  expect(other).toMatchObject({ server: "", username: "", password: "" });
  expect(connectionInputOf(other).ssh).toMatchObject({ host: "staging" });
  const back = changeSystem(other, "postgresql", profile);
  expect(back).toMatchObject({ server: "localhost:5432", username: "app", password: null });
  expect(isChanged(back, profile)).toBe(false);
});

test("a host typed by hand sends only the parts that were filled in", () => {
  const draft = { ...newDraft(), usesSsh: true, sshOther: true, sshHost: " bastion ", sshUser: " ", sshPort: "2222" };
  expect(connectionInputOf(draft).ssh).toEqual({ host: "bastion", port: 2222, signIn: { method: "config" } });
});

test("a profile without a name takes the server name", () => {
  expect(profileInputOf({ ...newDraft(), server: " db " }, "Untitled").name).toBe("db");
  expect(profileInputOf(newDraft(), "Untitled").name).toBe("Untitled");
});

test.each([
  "/data/boats.db",
  "~/boats.db",
  String.raw`C:\data\boats.db`,
  "d:/boats.db",
  String.raw`\\nas\data\boats.db`,
])("%s is a full path to an SQLite file", (server) => {
  const draft = { ...newDraft(), system: "sqlite" as const, server };
  expect(problemsOf(draft, true)).toEqual([]);
  expect(connectionInputOf(draft).server).toBe(server);
});

test.each(["", "boats.db", "data/boats.db", String.raw`data\boats.db`, "C:boats.db", "~boats.db"])(
  "%j is not a full path to an SQLite file",
  (server) => {
    expect(problemsOf({ ...newDraft(), system: "sqlite", server }, true)).toEqual(["server"]);
  },
);

test("finds what is missing before saving and before connecting", () => {
  const draft = { ...newDraft(), usesSsh: true, sshOther: true, sshPort: "70000", method: "key" as const };
  expect(problemsOf(draft, true)).toEqual(["username", "sshHost", "sshPort", "keyPath"]);
  const byPassword = { ...draft, username: "a", sshHost: "h", sshPort: "22", method: "password" as const };
  expect(problemsOf(byPassword, false)).toEqual([]);
  expect(problemsOf(byPassword, true)).toEqual(["sshSecret"]);
  expect(problemsOf({ ...byPassword, sshSecret: null }, true)).toEqual([]);
});
