import { useTranslation } from "react-i18next";
import type { Profile } from "@/client/api/generated/model";
import { connectsWithoutAsking } from "@/client/profiles";
import { Button } from "@/ui/primitives/button";
import { Skeleton } from "@/ui/primitives/skeleton";
import { cn } from "@/ui/utils";

type ProfileListProps = {
  profiles?: Profile[];
  selectedId?: string;
  onPick: (profile?: Profile) => void;
  onConnect: (profile: Profile) => void;
};

export function ProfileList({ profiles, selectedId, onPick, onConnect }: ProfileListProps) {
  const { t } = useTranslation();

  const noteOf = ({ hasPassword, savesPasswords, isOpen }: Profile) =>
    [
      t(hasPassword ? "connect.passwordSaved" : savesPasswords ? "connect.noPassword" : "connect.asksForPassword"),
      isOpen && t("connect.isOpen"),
    ]
      .filter(Boolean)
      .join(", ");

  return (
    <>
      <h2 className="px-5 pt-1.5 pb-2 font-semibold">{t("connect.saved")}</h2>
      {profiles?.length === 0 && <p className="px-5 py-1.5 text-muted">{t("connect.noSaved")}</p>}
      <ul aria-busy={!profiles}>
        {profiles
          ? profiles.map((profile) => (
              <li
                key={profile.id}
                className={cn("flex items-center gap-3 pr-5", profile.id === selectedId ? "bg-sel" : "hover:bg-raise")}
              >
                <button
                  type="button"
                  aria-pressed={profile.id === selectedId}
                  onClick={() => onPick(profile)}
                  className="min-h-[72px] min-w-0 flex-1 py-2 pl-5 text-left -outline-offset-2! tablet:min-h-15"
                >
                  <span className="block truncate font-medium">{profile.name}</span>
                  <span className="block truncate font-mono text-[11px] text-muted">
                    PostgreSQL, {profile.ssh ? `SSH ${profile.ssh.host}` : profile.server || "localhost:5432"}
                  </span>
                  <span className="block text-[11px] text-muted">{noteOf(profile)}</span>
                </button>
                {connectsWithoutAsking(profile) && (
                  <Button
                    aria-label={t("connect.connectTo", { name: profile.name })}
                    onClick={() => onConnect(profile)}
                    className="shrink-0"
                  >
                    {t("connect.connect")}
                  </Button>
                )}
              </li>
            ))
          : [0, 1, 2].map((row) => (
              <li key={row} className="flex min-h-[72px] flex-col justify-center gap-2 px-5 tablet:min-h-15">
                <Skeleton className="w-24" />
                <Skeleton className="w-44" />
              </li>
            ))}
      </ul>
      <button
        type="button"
        onClick={() => onPick()}
        className="min-h-11 w-full px-5 text-left text-link -outline-offset-2! hover:bg-raise"
      >
        {t("connect.new")}
      </button>
    </>
  );
}
