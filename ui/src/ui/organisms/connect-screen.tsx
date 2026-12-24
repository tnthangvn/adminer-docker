import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import type { Profile } from "@/client/api/generated/model";
import { useListProfiles } from "@/client/api/generated/profile/profile";
import { errorCodeOf } from "@/client/api/error-code";
import type { ApiError } from "@/client/api/request";
import { useLogin } from "@/client/hooks/use-login";
import { recallLogin, rememberLogin } from "@/client/last-login";
import { databasePath, databasesPath } from "@/client/paths";
import { BackToProfiles, ConnectionForm } from "@/ui/organisms/connection-form";
import { HostKeyDialog } from "@/ui/organisms/host-key-dialog";
import { ProfileList } from "@/ui/organisms/profile-list";
import { RequestError } from "@/ui/organisms/request-error";
import { UnreadableProfiles } from "@/ui/organisms/unreadable-profiles";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";
import { cn } from "@/ui/utils";

const PANELS = "flex flex-wrap gap-px overflow-hidden rounded-lg border border-edge bg-edge";
const LIST_PANEL = "min-w-0 flex-[1_1_320px] bg-panel py-3";
const FORM_PANEL = "min-w-0 flex-[2_1_440px] bg-panel";

export function ConnectScreen({ connectionEnded }: { connectionEnded: boolean }) {
  const { t } = useTranslation();
  const { data, error: latestError, isFetching, refetch } = useListProfiles({ query: { refetchOnWindowFocus: false } });
  const [error, setError] = useState(latestError);
  if (latestError && latestError !== error) setError(latestError);

  if (data) return <ConnectWorkspace profiles={data} connectionEnded={connectionEnded} />;

  if (!error) {
    return (
      <div className={PANELS}>
        <section aria-label={t("connect.saved")} className={LIST_PANEL}>
          <ProfileList onPick={() => {}} onConnect={() => {}} />
        </section>
        <div aria-hidden className={cn(FORM_PANEL, "flex min-h-[420px] flex-col gap-8 p-6 max-tablet:hidden")}>
          {[0, 1, 2, 3].map((row) => (
            <Skeleton key={row} className="h-[34px] w-full" />
          ))}
        </div>
      </div>
    );
  }

  const code = errorCodeOf(error);
  if (code && !code.startsWith("AUTH.")) {
    return (
      <ConnectWorkspace
        profiles={[]}
        connectionEnded={connectionEnded}
        listFailure={{ error, isRetrying: isFetching, retry: () => void refetch() }}
      />
    );
  }

  return (
    <div className="rounded-lg border border-edge bg-panel p-5">
      <RequestError error={error} title={t("app.loadFailed")} retrying={isFetching} onRetry={() => refetch()} />
    </div>
  );
}

type ConnectWorkspaceProps = {
  profiles: Profile[];
  connectionEnded: boolean;
  listFailure?: { error: ApiError; isRetrying: boolean; retry: () => void };
};

function ConnectWorkspace({ profiles, connectionEnded, listFailure }: ConnectWorkspaceProps) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [lastLogin] = useState(recallLogin);
  const [selectedId, setSelectedId] = useState(() => {
    if (lastLogin || connectionEnded) return profiles.find(({ id }) => id === lastLogin?.profileId)?.id;
    return profiles[0]?.id;
  });
  const [formKey, setFormKey] = useState(0);
  const [isFormOpen, setIsFormOpen] = useState(connectionEnded || (profiles.length === 0 && !listFailure));
  const [notice, setNotice] = useState("");

  const login = useLogin({
    onSaved: ({ id }) => setSelectedId(id),
    onConnected: (connection, { connection: typed }) => {
      rememberLogin({
        server: typed?.server ?? connection.server,
        username: connection.username,
        profileId: connection.profileId ?? undefined,
      });
      void navigate(
        connection.database ? databasePath(connection.id, connection.database) : databasesPath(connection.id),
      );
    },
  });

  const show = (profile: Profile | undefined, text = "") => {
    login.reset();
    setSelectedId(profile?.id);
    setFormKey(formKey + 1);
    setIsFormOpen(true);
    setNotice(text);
  };

  const pick = (profile?: Profile) => {
    if (!login.isPending) show(profile);
  };

  const connect = (profile: Profile) => {
    if (login.isPending) return;
    show(profile);
    login.logIn({ profileId: profile.id });
  };

  return (
    <>
      <div className={PANELS}>
        <section aria-label={t("connect.saved")} className={cn(LIST_PANEL, isFormOpen && "max-tablet:hidden")}>
          {listFailure ? (
            <div className="flex flex-col items-start gap-3 px-5 py-1.5">
              {errorCodeOf(listFailure.error) === "STORE.UNREADABLE" ? (
                <UnreadableProfiles
                  error={listFailure.error}
                  isRetrying={listFailure.isRetrying}
                  onRetry={listFailure.retry}
                />
              ) : (
                <RequestError
                  error={listFailure.error}
                  title={t("connect.savedFailed")}
                  retrying={listFailure.isRetrying}
                  onRetry={listFailure.retry}
                />
              )}
              <Button variant="link" className="px-0 tablet:hidden" onClick={() => pick()}>
                {t("connect.new")}
              </Button>
            </div>
          ) : (
            <ProfileList profiles={profiles} selectedId={selectedId} onPick={pick} onConnect={connect} />
          )}
        </section>
        <section aria-label={t("connect.form")} className={cn(FORM_PANEL, !isFormOpen && "max-tablet:hidden")}>
          <BackToProfiles onBack={() => setIsFormOpen(false)} />
          {connectionEnded && (
            <p role="status" className="px-4 pt-2 tablet:px-6 tablet:pt-5">
              {t("errors.CONNECTION.NOT_FOUND")}
            </p>
          )}
          <ConnectionForm
            key={formKey}
            profile={profiles.find(({ id }) => id === selectedId)}
            lastLogin={formKey === 0 && !lastLogin?.profileId ? lastLogin : undefined}
            canSave={!listFailure}
            login={login}
            notice={notice}
            onNotice={setNotice}
            onSaved={({ id }) => setSelectedId(id)}
            onDeleted={() => {
              show(undefined, t("connect.profileDeleted"));
              setIsFormOpen(false);
            }}
          />
        </section>
      </div>
      {login.unknownHost && (
        <HostKeyDialog hostKey={login.unknownHost} onTrust={login.trustHost} onCancel={login.reset} />
      )}
    </>
  );
}
