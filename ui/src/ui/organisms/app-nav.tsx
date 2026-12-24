import { Table2, Workflow } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Link, useMatch } from "react-router";
import { databasePath, schemaPath, tablesPath } from "@/client/paths";

type AppNavProps = { connectionId: string; database: string; schema?: string };

export function AppNav({ connectionId, database, schema }: AppNavProps) {
  const { t } = useTranslation();
  const isDiagram = useMatch({ path: "/c/:connectionId/:database/:schema/schema", caseSensitive: true }) !== null;
  const tables = schema ? tablesPath(connectionId, database, schema) : databasePath(connectionId, database);
  const items = [
    { to: tables, label: t("browse.tables.title"), icon: Table2, isCurrent: !isDiagram },
    ...(schema
      ? [
          {
            to: schemaPath(connectionId, database, schema),
            label: t("schema.title"),
            icon: Workflow,
            isCurrent: isDiagram,
          },
        ]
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
          className="flex h-13 items-center px-3 font-medium text-muted -outline-offset-2! hover:text-fg aria-[current=page]:text-fg aria-[current=page]:shadow-[inset_0_-2px_var(--amber)] max-tablet:h-full max-tablet:flex-1 max-tablet:flex-col max-tablet:justify-center max-tablet:gap-1 max-tablet:text-[11px] max-tablet:aria-[current=page]:shadow-[inset_0_2px_var(--amber)] desktop:h-11"
        >
          <Icon aria-hidden className="size-5 tablet:hidden" />
          {label}
        </Link>
      ))}
    </nav>
  );
}
