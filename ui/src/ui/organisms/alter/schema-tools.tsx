import { Ellipsis } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { newTablePath, type SchemaAddress } from "@/client/paths";
import { DropSchema } from "@/ui/organisms/alter/drop-schema";
import { NewSchema } from "@/ui/organisms/alter/new-schema";
import { Button } from "@/ui/primitives/button";
import { Menu, MenuItem } from "@/ui/primitives/menu";

export function SchemaTools({ address }: { address: SchemaAddress }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState<"new" | "drop">();
  const { data: connection } = useGetConnection(address.connectionId);
  const { alter, schemas } = connection?.capabilities ?? {};
  if (!alter) return null;

  return (
    <>
      <Link
        to={newTablePath(address)}
        className="flex h-11 items-center px-1 text-sm text-link hover:underline tablet:h-10 tablet:text-[13px] desktop:h-[30px] desktop:text-xs"
      >
        {t("alter.newTable")}
      </Link>
      {schemas && (
        <Menu
          align="end"
          trigger={
            <Button aria-label={t("alter.schemas.menu")} title={t("alter.schemas.menu")}>
              <Ellipsis aria-hidden className="size-3.5" />
            </Button>
          }
        >
          <MenuItem onSelect={() => setOpen("new")}>{t("alter.schemas.new")}</MenuItem>
          <MenuItem className="text-bin" onSelect={() => setOpen("drop")}>
            {t("alter.schemas.drop")}
          </MenuItem>
        </Menu>
      )}
      {open === "new" && (
        <NewSchema connectionId={address.connectionId} database={address.database} onClose={() => setOpen(undefined)} />
      )}
      {open === "drop" && <DropSchema address={address} onClose={() => setOpen(undefined)} />}
    </>
  );
}
