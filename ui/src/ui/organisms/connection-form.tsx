import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, LoaderCircle } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import type { Profile, ProfileInput, RevealSecretField } from "@/client/api/generated/model";
import {
  createProfile,
  deleteProfile,
  revealProfileSecret,
  updateProfile,
} from "@/client/api/generated/profile/profile";
import { System } from "@/client/api/redis";
import type { ApiError } from "@/client/api/request";
import {
  changeSystem,
  connectionInputOf,
  draftOf,
  isChanged,
  newDraft,
  problemsOf,
  profileInputOf,
  savedSecretsToKeep,
  secretsOf,
  type ConnectionDraft,
  type DraftProblem,
} from "@/client/connection-draft";
import { useErrorText } from "@/client/hooks/use-error-text";
import type { useLogin } from "@/client/hooks/use-login";
import type { LastLogin } from "@/client/last-login";
import { cacheProfile, uncacheProfile } from "@/client/profiles";
import { SYSTEMS } from "@/client/systems";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Field } from "@/ui/molecules/field";
import { PasswordInput } from "@/ui/molecules/password-input";
import { Segmented } from "@/ui/molecules/segmented";
import { SshFields } from "@/ui/organisms/ssh-fields";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { IntegerInput } from "@/ui/primitives/integer-input";
import { Select } from "@/ui/primitives/select";

type FieldName = "password" | "database" | "signIn" | DraftProblem;

const PROBLEM_TEXT = {
  server: "connect.fileRequired",
  username: "connect.usernameRequired",
  sshHost: "connect.sshHostRequired",
  sshPort: "connect.sshPortInvalid",
  keyPath: "connect.keyPathRequired",
  sshSecret: "connect.sshPasswordRequired",
} as const satisfies Record<DraftProblem, string>;

function fieldOfError(error: ApiError, draft: ConnectionDraft): FieldName | undefined {
  switch (errorCodeOf(error)) {
    case "CONNECTION.UNREACHABLE":
    case "CONNECTION.TIMED_OUT":
    case "CONNECTION.FILE_NOT_FOUND":
    case "CONNECTION.FILE_NOT_A_DATABASE":
    case "CONNECTION.FILE_NOT_ALLOWED":
      return "server";
    case "CONNECTION.LOGIN_FAILED":
      return "password";
    case "CONNECTION.DATABASE_NOT_FOUND":
      return "database";
    case "PROFILE.PASSWORD_REQUIRED":
      return draft.usesSsh && draft.method === "password" && draft.sshSecret === "" ? "sshSecret" : "password";
    case "SSH.UNREACHABLE":
    case "SSH.HOST_CHANGED":
      return "sshHost";
    case "SSH.LOGIN_FAILED":
      return { config: "signIn", key: "keyPath", password: "sshSecret" }[draft.method] as FieldName;
    case "SSH.KEY_UNREADABLE":
      return draft.method === "key" ? "keyPath" : "signIn";
    case "SSH.PASSPHRASE_REQUIRED":
    case "SSH.PASSPHRASE_WRONG":
      return draft.method === "key" ? "sshSecret" : "signIn";
    default:
      return undefined;
  }
}

type ConnectionFormProps = {
  profile?: Profile;
  lastLogin?: LastLogin;
  canSave: boolean;
  login: ReturnType<typeof useLogin>;
  notice: string;
  onNotice: (notice: string) => void;
  onSaved: (profile: Profile) => void;
  onDeleted: () => void;
};

export function ConnectionForm({
  profile,
  lastLogin,
  canSave,
  login,
  notice,
  onNotice,
  onSaved,
  onDeleted,
}: ConnectionFormProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const queryClient = useQueryClient();
  const form = useRef<HTMLFormElement>(null);
  const [edited, setEdited] = useState(() => (profile ? draftOf(profile) : newDraft(lastLogin)));
  const [revision, setRevision] = useState(0);
  const [checked, setChecked] = useState<"save" | "connect">();
  const [isDeleting, setIsDeleting] = useState(false);
  const [revealFailure, setRevealFailure] = useState<{ field: RevealSecretField; error: ApiError }>();

  const draft: ConnectionDraft = {
    ...edited,
    keep: edited.keep && canSave,
    password: edited.password ?? (profile?.hasPassword ? null : ""),
    sshSecret: edited.sshSecret ?? (profile?.hasSshSecret ? null : ""),
  };

  const save = useMutation<Profile, ApiError, ProfileInput>({
    gcTime: 0,
    mutationFn: (input) => (profile ? updateProfile(profile.id, input) : createProfile(input)),
    onSuccess: (saved) => {
      cacheProfile(queryClient, saved);
      onSaved(saved);
      setEdited(draftOf(saved));
      setRevision(revision + 1);
      setChecked(undefined);
      onNotice(t(profile ? "connect.changesSaved" : "connect.profileSaved"));
    },
  });
  const remove = useMutation<void, ApiError, string>({
    mutationFn: (id) => deleteProfile(id),
    onSuccess: (_, id) => {
      uncacheProfile(queryClient, id);
      onDeleted();
    },
  });

  const isBusy = login.isPending || save.isPending || remove.isPending;
  const failure = login.error ?? save.error ?? remove.error;
  const failedField = login.error ? fieldOfError(login.error, draft) : undefined;
  const problems = checked ? problemsOf(draft, checked === "connect") : [];
  const describe = (error: ApiError) => (
    <>
      {errorText(error)}
      <ErrorDetail>{error.info?.error?.message}</ErrorDetail>
    </>
  );
  const errorOf = (field: FieldName): ReactNode => {
    const problem = problems.find((name) => name === field);
    if (problem === "server" && draft.server.trim()) return t("connect.fileNotFull");
    if (problem) return t(PROBLEM_TEXT[problem]);
    if (login.error && failedField === field) return describe(login.error);
    if (revealFailure?.field === field) return describe(revealFailure.error);
    return undefined;
  };

  const focusField = (name: string) => form.current?.querySelector<HTMLElement>(`[name="${name}"]`)?.focus();
  useEffect(() => {
    if (login.error && failedField) focusField(failedField);
  }, [login.error, failedField]);

  const change = (next: ConnectionDraft) => {
    setEdited(next);
    setRevealFailure(undefined);
    onNotice("");
  };
  const set = (values: Partial<ConnectionDraft>) => change({ ...draft, ...values });

  const passes = (purpose: "save" | "connect") => {
    setChecked(purpose);
    save.reset();
    remove.reset();
    login.reset();
    onNotice("");
    const [first] = problemsOf(draft, purpose === "connect");
    if (first) focusField(first);
    return !first;
  };

  const profileInput = () => profileInputOf(draft, t("connect.untitled"));

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (isBusy || !passes("connect")) return;
    if (!profile && !draft.keep) {
      login.logIn({ connection: connectionInputOf(draft) });
      return;
    }
    login.logIn({
      profileId: profile?.id,
      secrets: secretsOf(draft),
      save: !profile || isChanged(draft, profile) ? profileInput() : undefined,
      keepSecrets: profile && savedSecretsToKeep(draft, profile),
    });
  };

  const reveal = (field: RevealSecretField) =>
    profile &&
    (async () => {
      setRevealFailure(undefined);
      try {
        return (await revealProfileSecret(profile.id, { field })).value;
      } catch (error) {
        setRevealFailure({ field, error: error as ApiError });
        throw error;
      }
    });

  const isRedis = draft.system === System.redis;
  const isFile = draft.system === System.sqlite;
  const serverLabel = isFile ? "connect.file" : draft.usesSsh ? "connect.serverOverSsh" : "connect.server";
  const opensTunnel = draft.usesSsh && !profile?.isOpen;

  return (
    <form
      ref={form}
      noValidate
      aria-label={t("connect.form")}
      onSubmit={submit}
      className="flex flex-col gap-4 px-4 pt-2 pb-5 tablet:px-6 tablet:pt-5 tablet:pb-6"
    >
      {canSave && (
        <Field label={t("connect.name")}>
          {(control) => (
            <Input
              {...control}
              placeholder={draft.server.trim() || t("connect.nameHint")}
              value={draft.name}
              onChange={(event) => set({ name: event.target.value })}
              className="font-sans"
            />
          )}
        </Field>
      )}
      <div className={isFile ? "grid gap-4" : "grid gap-4 tablet:grid-cols-2"}>
        <Field label={t("connect.system")}>
          {(control) => (
            <Select
              {...control}
              value={draft.system}
              onChange={({ target }) => {
                const system = Object.values(System).find((name) => name === target.value);
                if (system) change(changeSystem(draft, system, profile));
              }}
            >
              {Object.values(System).map((system) => (
                <option key={system} value={system}>
                  {SYSTEMS[system].name}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t(serverLabel)} error={errorOf("server")}>
          {(control) => (
            <Input
              {...control}
              name="server"
              placeholder={isFile ? t("connect.fileHint") : SYSTEMS[draft.system].server}
              value={draft.server}
              onChange={(event) => set({ server: event.target.value })}
            />
          )}
        </Field>
      </div>
      {!isFile && (
        <Segmented
          label={t("connect.reach")}
          value={draft.usesSsh ? "ssh" : "direct"}
          options={[
            { value: "direct", label: t("connect.direct") },
            { value: "ssh", label: t("connect.ssh") },
          ]}
          onChange={(value) => set({ usesSsh: value === "ssh" })}
        />
      )}
      {draft.usesSsh && (
        <SshFields
          key={revision}
          draft={draft}
          profile={profile}
          errorOf={errorOf}
          onChange={change}
          onReveal={reveal("sshSecret")}
        />
      )}
      {!isFile && (
        <>
          <div className="grid gap-4 tablet:grid-cols-2">
            <Field label={t(isRedis ? "connect.usernameOptional" : "connect.username")} error={errorOf("username")}>
              {(control) => (
                <Input
                  {...control}
                  name="username"
                  aria-required={!isRedis}
                  value={draft.username}
                  onChange={(event) => set({ username: event.target.value })}
                />
              )}
            </Field>
            <Field label={t(isRedis ? "connect.passwordOptional" : "connect.password")} error={errorOf("password")}>
              {(control) => (
                <PasswordInput
                  {...control}
                  key={`${draft.system} ${revision}`}
                  name="password"
                  secretName={t("connect.secret.password")}
                  placeholder={profile && !draft.savePasswords ? t("connect.askedAtLogin") : undefined}
                  value={draft.password}
                  onValueChange={(password) => set({ password })}
                  onReveal={reveal("password")}
                />
              )}
            </Field>
          </div>
          <Field label={t("connect.database")} error={errorOf("database")}>
            {(control) =>
              isRedis ? (
                <IntegerInput
                  {...control}
                  name="database"
                  placeholder="0"
                  value={draft.database}
                  onValueChange={(database) => set({ database })}
                />
              ) : (
                <Input
                  {...control}
                  name="database"
                  placeholder={t("connect.databaseHint")}
                  value={draft.database}
                  onChange={(event) => set({ database: event.target.value })}
                />
              )
            }
          </Field>
        </>
      )}
      <div className="flex flex-col gap-1 desktop:gap-2.5">
        {!profile && canSave && (
          <CheckboxField label={t("connect.keep")} checked={draft.keep} onChange={(keep) => set({ keep })} />
        )}
        {(profile || draft.keep) && !isFile && (
          <CheckboxField
            label={t("connect.savePasswords")}
            hint={t("connect.savePasswordsHint")}
            checked={draft.savePasswords}
            onChange={(savePasswords) => set({ savePasswords })}
          />
        )}
      </div>
      {failure && !failedField && (
        <div role="alert" className="text-xs text-bin">
          {describe(failure)}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-x-3.5 gap-y-2.5">
        <Button
          type="submit"
          variant="primary"
          aria-disabled={isBusy}
          className="max-tablet:w-full desktop:h-9 desktop:text-[13px]"
        >
          {login.isPending && <LoaderCircle aria-hidden className="size-4 motion-safe:animate-spin" />}
          {t(login.isPending ? "connect.connecting" : opensTunnel ? "connect.openTunnel" : "connect.logIn")}
        </Button>
        {(profile || draft.keep) && (
          <Button
            aria-disabled={isBusy}
            onClick={() => !isBusy && passes("save") && save.mutate(profileInput())}
            className="desktop:h-9 desktop:text-[13px]"
          >
            {t(profile ? "connect.saveChanges" : "connect.saveOnly")}
          </Button>
        )}
        <span role="status" className="text-xs text-ok">
          {login.isPending ? <span className="sr-only">{t("connect.connecting")}</span> : notice}
        </span>
        {profile && !isDeleting && (
          <Button variant="link" className="ml-auto" onClick={() => setIsDeleting(true)}>
            {t("connect.delete")}
          </Button>
        )}
        {profile && isDeleting && (
          <span className="ml-auto flex items-center gap-2 text-xs">
            {t("connect.deleteAsk")}
            <Button
              variant="link"
              className="text-bin"
              aria-disabled={isBusy}
              onClick={() => !isBusy && remove.mutate(profile.id)}
            >
              {t("connect.deleteYes")}
            </Button>
            <Button variant="link" autoFocus onClick={() => setIsDeleting(false)}>
              {t("connect.deleteNo")}
            </Button>
          </span>
        )}
      </div>
    </form>
  );
}

export function BackToProfiles({ onBack }: { onBack: () => void }) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      onClick={onBack}
      className="flex h-11 items-center gap-1 px-4 text-sm text-link tablet:hidden"
    >
      <ChevronLeft aria-hidden className="size-4" />
      {t("connect.saved")}
    </button>
  );
}
