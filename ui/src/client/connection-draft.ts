import {
  System,
  type ConnectionInput,
  type ConnectProfile,
  type Profile,
  type ProfileInput,
  type Ssh,
  type SshMethod,
} from "@/client/api/generated/model";
import type { LastLogin } from "@/client/last-login";

export type Secret = string | null;

export type ConnectionDraft = {
  name: string;
  server: string;
  username: string;
  password: Secret;
  database: string;
  usesSsh: boolean;
  sshHost: string;
  sshOther: boolean;
  sshUser: string;
  sshPort: string;
  method: SshMethod;
  keyPath: string;
  sshSecret: Secret;
  keep: boolean;
  savePasswords: boolean;
};

export type DraftProblem = "username" | "sshHost" | "sshPort" | "keyPath" | "sshSecret";

export const newDraft = (login?: LastLogin): ConnectionDraft => ({
  name: "",
  server: login?.server ?? "",
  username: login?.username ?? "",
  password: "",
  database: "",
  usesSsh: false,
  sshHost: "",
  sshOther: false,
  sshUser: "",
  sshPort: "",
  method: "config",
  keyPath: "",
  sshSecret: "",
  keep: true,
  savePasswords: true,
});

export const draftOf = (profile: Profile): ConnectionDraft => ({
  name: profile.name,
  server: profile.server,
  username: profile.username,
  password: profile.hasPassword ? null : "",
  database: profile.database ?? "",
  usesSsh: Boolean(profile.ssh),
  sshHost: profile.ssh?.host ?? "",
  sshOther: profile.ssh?.user != null || profile.ssh?.port != null,
  sshUser: profile.ssh?.user ?? "",
  sshPort: profile.ssh?.port?.toString() ?? "",
  method: profile.ssh?.method ?? "config",
  keyPath: profile.ssh?.path ?? "",
  sshSecret: profile.hasSshSecret ? null : "",
  keep: true,
  savePasswords: profile.savesPasswords,
});

export function changeMethod(draft: ConnectionDraft, method: SshMethod, profile?: Profile): ConnectionDraft {
  const isSaved = profile?.hasSshSecret && profile.ssh?.method === method;
  return { ...draft, method, sshSecret: isSaved ? null : "" };
}

export function problemsOf(draft: ConnectionDraft, connecting: boolean): DraftProblem[] {
  const problems: DraftProblem[] = [];
  if (!draft.username.trim()) problems.push("username");
  if (!draft.usesSsh) return problems;
  if (!draft.sshHost.trim()) problems.push("sshHost");
  if (draft.sshOther && draft.sshPort && !(Number(draft.sshPort) >= 1 && Number(draft.sshPort) <= 65535)) {
    problems.push("sshPort");
  }
  if (draft.method === "key" && !draft.keyPath.trim()) problems.push("keyPath");
  if (connecting && draft.method === "password" && draft.sshSecret === "") problems.push("sshSecret");
  return problems;
}

function sshOf(draft: ConnectionDraft, secret: string | undefined): Ssh | null {
  if (!draft.usesSsh) return null;
  const ssh: Ssh = { host: draft.sshHost.trim(), signIn: { method: "config" } };
  if (draft.sshOther && draft.sshUser.trim()) ssh.user = draft.sshUser.trim();
  if (draft.sshOther && draft.sshPort) ssh.port = Number(draft.sshPort);
  if (draft.method === "key") {
    ssh.signIn = { method: "key", path: draft.keyPath.trim(), ...(secret !== undefined && { passphrase: secret }) };
  }
  if (draft.method === "password") {
    ssh.signIn = { method: "password", ...(secret !== undefined && { password: secret }) };
  }
  return ssh;
}

function connectionOf(draft: ConnectionDraft, password: Secret, sshSecret: string | undefined): ConnectionInput {
  return {
    system: System.postgresql,
    server: draft.server.trim(),
    username: draft.username.trim(),
    ...(password !== null && { password }),
    database: draft.database.trim() || null,
    ssh: sshOf(draft, sshSecret),
  };
}

export const connectionInputOf = (draft: ConnectionDraft): ConnectionInput =>
  connectionOf(draft, draft.password ?? "", draft.sshSecret || undefined);

export function profileInputOf(draft: ConnectionDraft, untitled: string): ProfileInput {
  const { savePasswords, password, sshSecret } = draft;
  return {
    name: draft.name.trim() || draft.server.trim() || untitled,
    savePasswords,
    connection: connectionOf(draft, savePasswords ? password : null, (savePasswords ? sshSecret : null) ?? undefined),
  };
}

export function secretsOf(draft: ConnectionDraft): ConnectProfile {
  return {
    ...(draft.password && { password: draft.password }),
    ...(draft.usesSsh && draft.method !== "config" && draft.sshSecret && { sshSecret: draft.sshSecret }),
  };
}

export function isChanged(draft: ConnectionDraft, profile: Profile): boolean {
  const saved = draftOf(profile);
  const settings = (value: ConnectionDraft) =>
    JSON.stringify(profileInputOf({ ...value, password: null, sshSecret: null }, ""));
  if (settings(draft) !== settings(saved)) return true;
  if (!draft.savePasswords) return false;
  return draft.password !== saved.password || draft.sshSecret !== saved.sshSecret;
}

export function savedSecretsToKeep(draft: ConnectionDraft, profile: Profile): ("password" | "sshSecret")[] {
  if (draft.savePasswords || !profile.savesPasswords) return [];
  const usesSshSecret = draft.usesSsh && draft.method !== "config";
  return [
    ...(draft.password === null ? (["password"] as const) : []),
    ...(usesSshSecret && draft.sshSecret === null ? (["sshSecret"] as const) : []),
  ];
}
