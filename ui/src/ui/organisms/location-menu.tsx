import { ChevronDown } from "lucide-react";
import type { UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router";
import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { Menu, MenuItem, MenuLabel, MenuRadioGroup, MenuRadioItem } from "@/ui/primitives/menu";

type LocationMenuProps = {
  current: string;
  label: string;
  query: UseQueryResult<{ name: string }[], ApiError>;
  pathOf: (name: string) => string;
  onOpenChange: (open: boolean) => void;
};

export function LocationMenu({ current, label, query, pathOf, onOpenChange }: LocationMenuProps) {
  const { t } = useTranslation();
  const errorText = useErrorText();
  const navigate = useNavigate();
  const { data, error, refetch } = query;

  return (
    <Menu
      onOpenChange={onOpenChange}
      trigger={
        <button
          type="button"
          aria-label={label}
          title={current}
          className="flex h-11 min-w-0 items-center gap-1 rounded-[5px] text-fg hover:text-here desktop:h-[30px]"
        >
          <span className="truncate">{current}</span>
          <ChevronDown aria-hidden className="size-3 shrink-0 text-muted" />
        </button>
      }
    >
      {error ? (
        <>
          <MenuLabel role="alert">{errorText(error)}</MenuLabel>
          <MenuItem
            onSelect={(event) => {
              event.preventDefault();
              void refetch();
            }}
          >
            {t("app.retry")}
          </MenuItem>
        </>
      ) : data ? (
        <MenuRadioGroup value={current} onValueChange={(name) => navigate(pathOf(name))}>
          {data.map(({ name }) => (
            <MenuRadioItem key={name} value={name} className="font-mono">
              <span className="truncate">{name}</span>
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      ) : (
        <MenuLabel role="status">{t("app.loading")}</MenuLabel>
      )}
    </Menu>
  );
}
