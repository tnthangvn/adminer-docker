import { expect, test } from "vitest";
import type { Profile } from "@/client/api/generated/model";
import {
  changeMethod,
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

test("a host typed by hand sends only the parts that were filled in", () => {
  const draft = { ...newDraft(), usesSsh: true, sshOther: true, sshHost: " bastion ", sshUser: " ", sshPort: "2222" };
  expect(connectionInputOf(draft).ssh).toEqual({ host: "bastion", port: 2222, signIn: { method: "config" } });
});

test("a profile without a name takes the server name", () => {
  expect(profileInputOf({ ...newDraft(), server: " db " }, "Untitled").name).toBe("db");
  expect(profileInputOf(newDraft(), "Untitled").name).toBe("Untitled");
});

test("finds what is missing before saving and before connecting", () => {
  const draft = { ...newDraft(), usesSsh: true, sshOther: true, sshPort: "70000", method: "key" as const };
  expect(problemsOf(draft, true)).toEqual(["username", "sshHost", "sshPort", "keyPath"]);
  const byPassword = { ...draft, username: "a", sshHost: "h", sshPort: "22", method: "password" as const };
  expect(problemsOf(byPassword, false)).toEqual([]);
  expect(problemsOf(byPassword, true)).toEqual(["sshSecret"]);
  expect(problemsOf({ ...byPassword, sshSecret: null }, true)).toEqual([]);
});
