import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useListDatabases, useListSchemas } from "@/client/api/generated/browse/browse";
import { databasePath, tablesPath } from "@/client/paths";
import { LocationMenu } from "@/ui/organisms/location-menu";
import { cn } from "@/ui/utils";

type LocationBarProps = { connectionId: string; server?: string; database?: string; schema?: string };

export function LocationBar({ connectionId, server, database, schema }: LocationBarProps) {
  const { t } = useTranslation();
  const [databasesOpen, setDatabasesOpen] = useState(false);
  const [schemasOpen, setSchemasOpen] = useState(false);
  const databases = useListDatabases(connectionId, { query: { enabled: databasesOpen } });
  const schemas = useListSchemas(connectionId, database ?? "", {
    query: { enabled: schemasOpen && database !== undefined },
  });

  return (
    <div
      role="group"
      aria-label={t("browse.location")}
      className="flex min-w-0 flex-1 items-center gap-1.5 font-mono text-[13px] text-muted tablet:gap-2 desktop:flex-initial desktop:text-xs"
    >
      <span aria-hidden className="size-2 shrink-0 rounded-full bg-ok" />
      <span className={cn("truncate", database && "max-desktop:hidden")}>{server}</span>
      {database && (
        <>
          <span aria-hidden className="max-desktop:hidden">
            /
          </span>
          <LocationMenu
            current={database}
            label={t("browse.changeDatabase", { name: database })}
            query={databases}
            pathOf={(name) => databasePath(connectionId, name)}
            onOpenChange={setDatabasesOpen}
          />
        </>
      )}
      {database && schema && (
        <>
          <span aria-hidden>/</span>
          <LocationMenu
            current={schema}
            label={t("browse.changeSchema", { name: schema })}
            query={schemas}
            pathOf={(name) => tablesPath(connectionId, database, name)}
            onOpenChange={setSchemasOpen}
          />
        </>
      )}
    </div>
  );
}
