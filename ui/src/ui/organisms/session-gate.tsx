import { useQueryClient } from "@tanstack/react-query";
import { LoaderCircle } from "lucide-react";
import { useEffect, useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import { getGetConnectionUrl } from "@/client/api/generated/connection/connection";
import type { Profile } from "@/client/api/generated/model";
import { getListProfilesQueryKey, useListProfiles } from "@/client/api/generated/profile/profile";
import { draftOf, profileInputOf, secretsOf } from "@/client/connection-draft";
import { queriesUnder } from "@/client/api/query-url";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { useLogin } from "@/client/hooks/use-login";
import { usePasswordNeeded } from "@/client/hooks/use-password-needed";
import { useReconnecting } from "@/client/hooks/use-reconnecting";
import { rememberLogin } from "@/client/last-login";
import { addressOf } from "@/client/systems";
import { CheckboxField } from "@/ui/molecules/checkbox-field";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Field } from "@/ui/molecules/field";
import { PasswordInput } from "@/ui/molecules/password-input";
import { HostKeyDialog } from "@/ui/organisms/host-key-dialog";
import { AlertDialog } from "@/ui/primitives/alert-dialog";
import { Button } from "@/ui/primitives/button";

const isPassphraseError = (error: ApiError) => {
  const code = errorCodeOf(error);
  return code === "SSH.PASSPHRASE_REQUIRED" || code === "SSH.PASSPHRASE_WRONG";
};

export function SessionGate({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const passwordNeeded = usePasswordNeeded();
  const isAsking = passwordNeeded.connectionId === connectionId;
  const isReconnecting = useReconnecting(connectionId);
  const { data: profiles } = useListProfiles({ query: { enabled: isAsking || isReconnecting } });
  const profile = profiles?.find(({ id }) => id === connectionId);

  if (!isAsking && !isReconnecting) return null;

  const leave = () => {
    if (profile) rememberLogin({ server: profile.server, username: profile.username, profileId: profile.id });
    passwordNeeded.clear();
    void navigate("/");
  };

  return (
    <AlertDialog
      fullScreen
      title={t(isAsking ? "connect.session.ended" : "connect.session.reconnecting")}
      description={t(isAsking ? "connect.session.endedText" : "connect.session.reconnectingText")}
    >
      {profile && (
        <div className="rounded-md border border-edge bg-ink px-3 py-2.5">
          <p className="truncate font-medium">{profile.name}</p>
          <p className="font-mono text-[11px] wrap-anywhere text-muted">
            {[addressOf(profile), profile.username].filter(Boolean).join(", ")}
          </p>
        </div>
      )}
      {isAsking ? (
        profile && <PasswordForm profile={profile} onDone={passwordNeeded.clear} />
      ) : (
        <div
          role="progressbar"
          aria-label={t("connect.session.reconnecting")}
          className="h-[3px] overflow-hidden rounded-[2px] bg-edge"
        >
          <div className="h-full w-2/5 bg-amber motion-safe:animate-slide motion-reduce:w-full" />
        </div>
      )}
      <Button variant="link" className="self-start" onClick={leave}>
        {t("connect.session.other")}
      </Button>
    </AlertDialog>
  );
}

function PasswordForm({ profile, onDone }: { profile: Profile; onDone: () => void }) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const queryClient = useQueryClient();
  const form = useRef<HTMLFormElement>(null);
  const [password, setPassword] = useState("");
  const [sshSecret, setSshSecret] = useState("");
  const [savesPassword, setSavesPassword] = useState(false);
  const [isChecked, setIsChecked] = useState(false);
  const [needsPassphrase, setNeedsPassphrase] = useState(false);

  const login = useLogin({
    onConnected: () => {
      onDone();
      void queryClient.invalidateQueries({ queryKey: getListProfilesQueryKey() });
      void queryClient.invalidateQueries(queriesUnder(getGetConnectionUrl(profile.id)));
    },
    onFailed: (error) => {
      if (isPassphraseError(error) && profile.ssh?.method === "key") setNeedsPassphrase(true);
    },
  });
  const passphraseError = needsPassphrase && login.error && isPassphraseError(login.error) ? login.error : undefined;

  useEffect(() => {
    if (passphraseError) form.current?.querySelector<HTMLElement>('[name="sshSecret"]')?.focus();
  }, [passphraseError]);

  const method = profile.ssh?.method;
  const asksSsh = needsPassphrase || (!profile.hasSshSecret && method === "password");
  const asksPassword = !profile.hasPassword || !asksSsh;
  const isSshMissing = isChecked && method === "password" && asksSsh && !sshSecret;
  const isPassphrase = method === "key";

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (login.isPending) return;
    setIsChecked(true);
    if (method === "password" && asksSsh && !sshSecret) return;
    const draft = { ...draftOf(profile), savePasswords: true };
    if (asksPassword) draft.password = password;
    if (asksSsh) draft.sshSecret = sshSecret;
    login.logIn({
      profileId: profile.id,
      secrets: secretsOf(draft),
      saveAfter: savesPassword ? profileInputOf(draft, profile.name) : undefined,
    });
  };

  return (
    <form ref={form} noValidate onSubmit={submit} className="flex flex-col gap-3.5">
      {asksSsh && (
        <Field
          label={t(isPassphrase ? "connect.passphrase" : "connect.sshPassword")}
          error={isSshMissing ? t("connect.sshPasswordRequired") : passphraseError && errorText(passphraseError)}
        >
          {(control) => (
            <PasswordInput
              {...control}
              name="sshSecret"
              secretName={t(isPassphrase ? "connect.secret.passphrase" : "connect.secret.sshPassword")}
              value={sshSecret}
              onValueChange={setSshSecret}
            />
          )}
        </Field>
      )}
      {asksPassword && (
        <Field label={t("connect.password")}>
          {(control) => (
            <PasswordInput
              {...control}
              secretName={t("connect.secret.password")}
              value={password}
              onValueChange={setPassword}
            />
          )}
        </Field>
      )}
      <CheckboxField
        label={t("connect.session.savePassword")}
        hint={t("connect.session.savePasswordHint")}
        checked={savesPassword}
        onChange={setSavesPassword}
      />
      {login.error && !passphraseError && (
        <div role="alert" className="text-xs text-bin">
          {errorText(login.error)}
          <ErrorDetail>{login.error.info?.error?.message}</ErrorDetail>
        </div>
      )}
      <Button
        type="submit"
        variant="primary"
        aria-disabled={login.isPending}
        className="w-full desktop:h-9 desktop:text-[13px]"
      >
        {login.isPending && <LoaderCircle aria-hidden className="size-4 motion-safe:animate-spin" />}
        {t(login.isPending ? "connect.connecting" : "connect.session.logIn")}
      </Button>
      {login.unknownHost && (
        <HostKeyDialog hostKey={login.unknownHost} onTrust={login.trustHost} onCancel={login.reset} />
      )}
    </form>
  );
}
