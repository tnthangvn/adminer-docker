import { Download, KeyRound, SquareTerminal, Table2, Upload, Workflow } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link, useMatch } from "react-router";
import {
  databasePath,
  redisCommandPath,
  redisKeysPath,
  SCHEMA_PAGES,
  schemaPagePath,
  tablesPath,
} from "@/client/paths";

type AppNavProps = {
  connectionId: string;
  database: string;
  schema?: string;
  isRedis: boolean;
  runsSql: boolean;
};

export function AppNav({ connectionId, database, schema, isRedis, runsSql }: AppNavProps) {
  const { t } = useTranslation();
  const opened = useMatch("/c/:connectionId/:database/:schema/:page")?.params.page;
  const pages = [
    { page: "schema" as const, label: t("schema.title"), icon: Workflow },
    ...(runsSql
      ? [
          { page: "sql" as const, label: t("query.menu"), icon: SquareTerminal },
          { page: "import" as const, label: t("transfer.import.menu"), icon: Upload },
          { page: "export" as const, label: t("transfer.export.menu"), icon: Download },
        ]
      : []),
  ];
  const current = SCHEMA_PAGES.find((page) => page === opened);
  const isCommand = useMatch("/r/:connectionId/:database/command") !== null;
  const tables = schema ? tablesPath(connectionId, database, schema) : databasePath(connectionId, database);
  const items = isRedis
    ? [
        {
          to: redisKeysPath(connectionId, database),
          label: t("redis.keys.title"),
          icon: KeyRound,
          isCurrent: !isCommand,
        },
        {
          to: redisCommandPath(connectionId, database),
          label: t("redis.command.title"),
          icon: SquareTerminal,
          isCurrent: isCommand,
        },
      ]
    : [
        { to: tables, label: t("browse.tables.title"), icon: Table2, isCurrent: !current },
        ...(schema
          ? pages.map(({ page, label, icon }) => ({
              to: schemaPagePath({ connectionId, database, schema }, page),
              label,
              icon,
              isCurrent: page === current,
            }))
          : []),
      ];

  return (
    <nav
      aria-label={t("browse.menu")}
      className="flex shrink-0 max-tablet:fixed max-tablet:inset-x-0 max-tablet:bottom-0 max-tablet:z-10 max-tablet:h-[60px] max-tablet:border-t max-tablet:border-edge max-tablet:bg-panel"
    >
      {items.map(({ to, label, icon: Icon, isCurrent }) => (
        <Link
          key={to}
          to={to}
          aria-current={isCurrent ? "page" : undefined}
          className="flex h-13 items-center px-2 font-medium desktop:px-3 text-muted -outline-offset-2! hover:text-fg aria-[current=page]:text-fg aria-[current=page]:shadow-[inset_0_-2px_var(--amber)] max-tablet:h-full max-tablet:flex-1 max-tablet:flex-col max-tablet:justify-center max-tablet:gap-1 max-tablet:text-[11px] max-tablet:aria-[current=page]:shadow-[inset_0_2px_var(--amber)] desktop:h-11"
        >
          <Icon aria-hidden className="size-5 tablet:hidden" />
          {label}
        </Link>
      ))}
    </nav>
  );
}
