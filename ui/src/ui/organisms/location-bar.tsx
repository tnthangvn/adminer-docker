import { ArrowLeftRight } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useListDatabases, useListSchemas } from "@/client/api/generated/browse/browse";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { System } from "@/client/api/generated/model";
import { useGetRedisOverview } from "@/client/api/redis";
import { useHasSchemas } from "@/client/hooks/use-has-schemas";
import {
  databasePath,
  databasesPath,
  type DatabasesState,
  redisDatabasesPath,
  redisKeysPath,
  tablesPath,
} from "@/client/paths";
import { fileNameOf } from "@/client/systems";
import { LocationMenu } from "@/ui/organisms/location-menu";
import { cn } from "@/ui/utils";

type LocationBarProps = {
  connectionId: string;
  server?: string;
  database?: string;
  schema?: string;
  isRedis: boolean;
  serverSql?: { database?: string };
};

export function LocationBar(props: LocationBarProps) {
  const { connectionId, server, database, schema, isRedis, serverSql } = props;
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

  const current = database ?? serverSql?.database ?? (serverSql && t("browse.noDatabase"));
  const hasDatabase = (database ?? serverSql?.database) !== undefined;
  const isServerHidden = !isFile && current !== undefined;
  const place = isFile ? fileNameOf(connection.server) : server;
  const chooseConnection = t("browse.chooseConnection");

  return (
    <div
      role="group"
      aria-label={t("browse.location")}
      className="flex min-w-0 flex-1 items-center gap-1.5 font-mono text-[13px] text-muted tablet:gap-2 desktop:flex-initial desktop:text-xs"
    >
      <Link
        to="/"
        aria-label={place ? `${chooseConnection}: ${place}` : chooseConnection}
        title={isFile ? `${chooseConnection}\n${connection.server}` : chooseConnection}
        className={cn(
          "flex h-11 min-w-0 items-center gap-1.5 rounded-[5px] hover:text-here desktop:h-[30px]",
          isServerHidden && "max-desktop:min-w-8 max-desktop:shrink-0 max-desktop:justify-center",
        )}
      >
        <span aria-hidden className="size-2 shrink-0 rounded-full bg-ok" />
        <span className={cn("truncate", isFile && "text-fg", isServerHidden && "max-desktop:hidden")}>{place}</span>
        <ArrowLeftRight aria-hidden className="size-3 shrink-0 text-muted" />
      </Link>
      {current && connection && !isFile && (
        <>
          <span aria-hidden className="max-desktop:hidden">
            /
          </span>
          <LocationMenu
            current={current}
            label={hasDatabase ? t("browse.changeDatabase", { name: current }) : t("browse.openDatabase")}
            query={isRedis ? redisDatabases : databases}
            findLabel={t("browse.databases.filter")}
            noMatch={t("browse.databases.noMatch")}
            pathOf={(name) => (isRedis ? redisKeysPath : databasePath)(connectionId, name)}
            pinned={{
              label: t("browse.databases.all"),
              path: (isRedis ? redisDatabasesPath : databasesPath)(connectionId),
            }}
            create={
              connection.capabilities?.createDatabases
                ? {
                    label: t("browse.databases.create.ask"),
                    path: databasesPath(connectionId),
                    state: { createsDatabase: true } satisfies DatabasesState,
                  }
                : undefined
            }
            open={databasesOpen}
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
            findLabel={t("browse.schemas.filter")}
            noMatch={t("browse.schemas.noMatch")}
            pathOf={(name) => tablesPath(connectionId, database, name)}
            open={schemasOpen}
            onOpenChange={setSchemasOpen}
          />
        </>
      )}
    </div>
  );
}
