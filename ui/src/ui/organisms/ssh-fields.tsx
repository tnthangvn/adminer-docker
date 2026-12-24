import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { SshMethod, type Profile } from "@/client/api/generated/model";
import { useListSshHosts } from "@/client/api/generated/ssh/ssh";
import { changeMethod, type ConnectionDraft } from "@/client/connection-draft";
import { Field } from "@/ui/molecules/field";
import { PasswordInput } from "@/ui/molecules/password-input";
import { Input } from "@/ui/primitives/input";
import { IntegerInput } from "@/ui/primitives/integer-input";
import { Select } from "@/ui/primitives/select";

const OTHER = "\n";

type SshFieldsProps = {
  draft: ConnectionDraft;
  profile?: Profile;
  errorOf: (field: "sshHost" | "sshPort" | "signIn" | "keyPath" | "sshSecret") => ReactNode;
  onChange: (draft: ConnectionDraft) => void;
  onReveal?: () => Promise<string>;
};

export function SshFields({ draft, profile, errorOf, onChange, onReveal }: SshFieldsProps) {
  const { t } = useTranslation();
  const { data: hosts, error } = useListSshHosts();
  const aliases = hosts?.map(({ alias }) => alias) ?? [];
  const listed = !draft.sshHost || aliases.includes(draft.sshHost) ? aliases : [draft.sshHost, ...aliases];
  const nothingListed = (hosts !== undefined || error !== null) && aliases.length === 0 && !draft.sshHost;
  const isOther = draft.sshOther || nothingListed;
  const set = (change: Partial<ConnectionDraft>) => onChange({ ...draft, ...change });

  return (
    <>
      <div className="grid gap-4 tablet:grid-cols-2">
        <Field label={t("connect.sshHost")} error={isOther ? undefined : errorOf("sshHost")}>
          {(control) => (
            <Select
              {...control}
              name={isOther ? undefined : "sshHost"}
              className="font-mono"
              value={isOther ? OTHER : draft.sshHost}
              onChange={({ target }) =>
                set(target.value === OTHER ? { sshOther: true } : { sshOther: false, sshHost: target.value })
              }
            >
              {!isOther && !draft.sshHost && <option value="">{t("connect.sshHostChoose")}</option>}
              {listed.map((alias) => (
                <option key={alias} value={alias}>
                  {alias}
                </option>
              ))}
              <option value={OTHER}>{t("connect.sshHostOther")}</option>
            </Select>
          )}
        </Field>
        <Field label={t("connect.signIn")} error={errorOf("signIn")}>
          {(control) => (
            <Select
              {...control}
              name="signIn"
              value={draft.method}
              onChange={({ target }) => {
                const method = Object.values(SshMethod).find((option) => option === target.value);
                if (method) onChange(changeMethod(draft, method, profile));
              }}
            >
              {Object.values(SshMethod).map((method) => (
                <option key={method} value={method}>
                  {t(`connect.method.${method}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {isOther && (
        <>
          <Field label={t("connect.sshHostName")} error={errorOf("sshHost")}>
            {(control) => (
              <Input
                {...control}
                name="sshHost"
                aria-required
                value={draft.sshHost}
                onChange={(event) => set({ sshOther: true, sshHost: event.target.value })}
              />
            )}
          </Field>
          <div className="grid gap-4 tablet:grid-cols-2">
            <Field label={t("connect.sshUser")}>
              {(control) => (
                <Input
                  {...control}
                  value={draft.sshUser}
                  onChange={(event) => set({ sshOther: true, sshUser: event.target.value })}
                />
              )}
            </Field>
            <Field label={t("connect.sshPort")} error={errorOf("sshPort")}>
              {(control) => (
                <IntegerInput
                  {...control}
                  name="sshPort"
                  placeholder="22"
                  value={draft.sshPort}
                  onValueChange={(sshPort) => set({ sshOther: true, sshPort })}
                />
              )}
            </Field>
          </div>
        </>
      )}
      {draft.method === "key" && (
        <Field label={t("connect.keyPath")} error={errorOf("keyPath")}>
          {(control) => (
            <Input
              {...control}
              name="keyPath"
              aria-required
              placeholder="~/.ssh/id_ed25519"
              value={draft.keyPath}
              onChange={(event) => set({ keyPath: event.target.value })}
            />
          )}
        </Field>
      )}
      {draft.method !== "config" && (
        <Field
          label={t(draft.method === "key" ? "connect.passphrase" : "connect.sshPassword")}
          error={errorOf("sshSecret")}
        >
          {(control) => (
            <PasswordInput
              {...control}
              key={draft.method}
              name="sshSecret"
              secretName={t(draft.method === "key" ? "connect.secret.passphrase" : "connect.secret.sshPassword")}
              placeholder={
                draft.method === "key"
                  ? t("connect.passphraseHint")
                  : profile && !draft.savePasswords
                    ? t("connect.askedAtLogin")
                    : undefined
              }
              value={draft.sshSecret}
              onValueChange={(sshSecret) => set({ sshSecret })}
              onReveal={onReveal}
            />
          )}
        </Field>
      )}
    </>
  );
}
