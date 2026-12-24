import { LoaderCircle } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import { errorCodeOf } from "@/client/api/error-code";
import { useOpenConnection } from "@/client/api/generated/connection/connection";
import { System, type ErrorCode } from "@/client/api/generated/model";
import { useErrorText } from "@/client/hooks/use-error-text";
import { recallLogin, rememberLogin } from "@/client/last-login";
import { databasePath, databasesPath } from "@/client/paths";
import { ErrorDetail } from "@/ui/molecules/error-detail";
import { Field } from "@/ui/molecules/field";
import { PasswordInput } from "@/ui/molecules/password-input";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";
import { Select } from "@/ui/primitives/select";

const FIELD_OF_ERROR: Partial<Record<ErrorCode, "server" | "password" | "database">> = {
  "CONNECTION.UNREACHABLE": "server",
  "CONNECTION.TIMED_OUT": "server",
  "CONNECTION.LOGIN_FAILED": "password",
  "CONNECTION.DATABASE_NOT_FOUND": "database",
};

export function ConnectionForm() {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const navigate = useNavigate();
  const [lastLogin] = useState(recallLogin);
  const [server, setServer] = useState(lastLogin?.server ?? "");
  const [username, setUsername] = useState(lastLogin?.username ?? "");
  const [password, setPassword] = useState("");
  const [database, setDatabase] = useState("");
  const [submitted, setSubmitted] = useState(false);
  const inputs = {
    server: useRef<HTMLInputElement>(null),
    username: useRef<HTMLInputElement>(null),
    password: useRef<HTMLInputElement>(null),
    database: useRef<HTMLInputElement>(null),
  };
  const { mutate, isPending, error } = useOpenConnection({ mutation: { gcTime: 0 } });

  const code = error ? errorCodeOf(error) : undefined;
  const errorField = code && FIELD_OF_ERROR[code];
  const failure = error && (
    <>
      {errorText(error)}
      <ErrorDetail>{error.info?.error?.message}</ErrorDetail>
    </>
  );
  const failureOf = (field: typeof errorField) => (errorField === field ? failure : undefined);

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (isPending) return;
    setSubmitted(true);
    const login = { server: server.trim(), username: username.trim() };
    if (!login.username) {
      inputs.username.current?.focus();
      return;
    }
    const chosen = database.trim();
    mutate(
      { data: { system: System.postgresql, ...login, password, database: chosen || null } },
      {
        onSuccess: ({ id }) => {
          rememberLogin(login);
          void navigate(chosen ? databasePath(id, chosen) : databasesPath(id));
        },
        onError: (failed) => {
          const failedCode = errorCodeOf(failed);
          const field = failedCode && FIELD_OF_ERROR[failedCode];
          if (field) inputs[field].current?.focus();
        },
      },
    );
  };

  return (
    <form noValidate aria-label={t("connect.form")} onSubmit={submit} className="flex flex-col gap-4">
      <div className="grid gap-4 tablet:grid-cols-2">
        <Field label={t("connect.system")}>
          {(control) => (
            <Select {...control}>
              <option value={System.postgresql}>PostgreSQL</option>
            </Select>
          )}
        </Field>
        <Field label={t("connect.server")} error={failureOf("server")}>
          {(control) => (
            <Input
              {...control}
              ref={inputs.server}
              placeholder="localhost:5432"
              value={server}
              onChange={(event) => setServer(event.target.value)}
            />
          )}
        </Field>
        <Field
          label={t("connect.username")}
          error={submitted && !username.trim() ? t("connect.usernameRequired") : undefined}
        >
          {(control) => (
            <Input
              {...control}
              ref={inputs.username}
              aria-required
              value={username}
              onChange={(event) => setUsername(event.target.value)}
            />
          )}
        </Field>
        <Field label={t("connect.password")} error={failureOf("password")}>
          {(control) => (
            <PasswordInput
              {...control}
              ref={inputs.password}
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          )}
        </Field>
      </div>
      <Field label={t("connect.database")} error={failureOf("database")}>
        {(control) => (
          <Input
            {...control}
            ref={inputs.database}
            placeholder={t("connect.databaseHint")}
            value={database}
            onChange={(event) => setDatabase(event.target.value)}
          />
        )}
      </Field>
      {failure && !errorField && (
        <div role="alert" className="text-xs text-bin">
          {failure}
        </div>
      )}
      <Button
        type="submit"
        variant="primary"
        aria-disabled={isPending}
        className="mt-1 self-start max-tablet:w-full desktop:h-9 desktop:text-[13px]"
      >
        {isPending && <LoaderCircle aria-hidden className="size-4 motion-safe:animate-spin" />}
        {t(isPending ? "connect.connecting" : "connect.logIn")}
      </Button>
      <span role="status" className="sr-only">
        {isPending && t("connect.connecting")}
      </span>
    </form>
  );
}
