import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useListDatabases, useListSchemas } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useGetRedisOverview } from "@/client/api/redis";
import { useHasSchemas } from "@/client/hooks/use-has-schemas";
import { databasePath, redisKeysPath, tablesPath } from "@/client/paths";
import { fileNameOf } from "@/client/systems";
import { LocationMenu } from "@/ui/organisms/location-menu";
import { cn } from "@/ui/utils";

type LocationBarProps = {
  connectionId: string;
  server?: string;
  database?: string;
  schema?: string;
  isRedis: boolean;
};

export function LocationBar({ connectionId, server, database, schema, isRedis }: LocationBarProps) {
  const { t } = useTranslation();
  const hasSchemas = useHasSchemas(connectionId);
  const { data: connection } = useGetConnection(connectionId);
  const isFile = connection?.system === System.sqlite;
  const [databasesOpen, setDatabasesOpen] = useState(false);
  const [schemasOpen, setSchemasOpen] = useState(false);
  const databases = useListDatabases(connectionId, { query: { enabled: databasesOpen && !isRedis } });
  const redisDatabases = useGetRedisOverview(connectionId, {
    query: {
      enabled: databasesOpen && isRedis,
      select: ({ databases }) => databases.map(({ index }) => ({ name: String(index) })),
    },
  });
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
      {isFile ? (
        <span title={connection.server} className="truncate text-fg">
          {fileNameOf(connection.server)}
        </span>
      ) : (
        <span className={cn("truncate", database && "max-desktop:hidden")}>{server}</span>
      )}
      {database && connection && !isFile && (
        <>
          <span aria-hidden className="max-desktop:hidden">
            /
          </span>
          <LocationMenu
            current={database}
            label={t("browse.changeDatabase", { name: database })}
            query={isRedis ? redisDatabases : databases}
            pathOf={(name) => (isRedis ? redisKeysPath : databasePath)(connectionId, name)}
            onOpenChange={setDatabasesOpen}
          />
        </>
      )}
      {database && schema && connection && hasSchemas && (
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
