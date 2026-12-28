import { Database, Download, KeyRound, SquareTerminal, Table2, Upload, Workflow, type LucideIcon } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link, useMatch } from "react-router";
import {
  databasePath,
  databasesPath,
  redisCommandPath,
  redisDatabasesPath,
  redisKeysPath,
  SCHEMA_PAGES,
  schemaPagePath,
  serverSqlPath,
  tablesPath,
} from "@/client/paths";
import { cn } from "@/ui/utils";

type NavItem = { to: string; label: string; icon: LucideIcon; isCurrent: boolean; className?: string };

type AppNavProps = {
  connectionId: string;
  database?: string;
  schema?: string;
  isRedis: boolean;
  hasDatabases: boolean;
  runsSql: boolean;
  runsServerSql: boolean;
  isServerSql: boolean;
};

export function AppNav(props: AppNavProps) {
  const { connectionId, database, schema, isRedis, hasDatabases, runsSql, runsServerSql, isServerSql } = props;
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
  const redisPages = (index: string) => [
    {
      to: redisKeysPath(connectionId, index),
      label: t("redis.keys.title"),
      icon: KeyRound,
      isCurrent: !isCommand,
    },
    {
      to: redisCommandPath(connectionId, index),
      label: t("redis.command.title"),
      icon: SquareTerminal,
      isCurrent: isCommand,
    },
  ];
  const sqlPages = (name: string) => [
    {
      to: schema ? tablesPath(connectionId, name, schema) : databasePath(connectionId, name),
      label: t("browse.tables.title"),
      icon: Table2,
      isCurrent: !current,
    },
    ...(schema
      ? pages.map(({ page, label, icon }) => ({
          to: schemaPagePath({ connectionId, database: name, schema }, page),
          label,
          icon,
          isCurrent: page === current,
        }))
      : []),
  ];
  const databases = {
    to: (isRedis ? redisDatabasesPath : databasesPath)(connectionId),
    label: t("browse.databases.title"),
    icon: Database,
    isCurrent: database === undefined && !isServerSql,
    className: "max-desktop:hidden",
  };
  const serverSql = {
    to: serverSqlPath(connectionId),
    label: t("query.menu"),
    icon: SquareTerminal,
    isCurrent: isServerSql,
  };
  const items: NavItem[] = [
    ...(hasDatabases ? [databases] : []),
    ...(database === undefined
      ? runsServerSql
        ? [serverSql]
        : []
      : isRedis
        ? redisPages(database)
        : sqlPages(database)),
  ];

  return (
    <nav
      aria-label={t("browse.menu")}
      className={cn(
        "flex shrink-0 max-tablet:fixed max-tablet:inset-x-0 max-tablet:bottom-0 max-tablet:z-10 max-tablet:h-[60px] max-tablet:border-t max-tablet:border-edge max-tablet:bg-panel",
        database === undefined && "max-desktop:hidden",
      )}
    >
      {items.map(({ to, label, icon: Icon, isCurrent, className }) => (
        <Link
          key={to}
          to={to}
          aria-current={isCurrent ? "page" : undefined}
          className={cn(
            "flex h-13 items-center px-2 font-medium desktop:px-3 text-muted -outline-offset-2! hover:text-fg aria-[current=page]:text-fg aria-[current=page]:shadow-[inset_0_-2px_var(--amber)] max-tablet:h-full max-tablet:flex-1 max-tablet:flex-col max-tablet:justify-center max-tablet:gap-1 max-tablet:text-[11px] max-tablet:aria-[current=page]:shadow-[inset_0_2px_var(--amber)] desktop:h-11",
            className,
          )}
        >
          <Icon aria-hidden className="size-5 tablet:hidden" />
          {label}
        </Link>
      ))}
    </nav>
  );
}
