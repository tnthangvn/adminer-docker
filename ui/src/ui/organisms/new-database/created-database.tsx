import { X } from "lucide-react";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { Button, buttonLook } from "@/ui/primitives/button";

type CreatedDatabaseProps = { name: string; path: string; onClose: () => void };

export function CreatedDatabase({ name, path, onClose }: CreatedDatabaseProps) {
  const { t } = useTranslation();
  const linkRef = useRef<HTMLAnchorElement>(null);
  useEffect(() => linkRef.current?.focus(), []);

  return (
    <div className="mx-4 mb-3 flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 rounded-[7px] border border-ok bg-panel py-1.5 pr-1.5 pl-3.5 tablet:mx-5">
      <p role="status" className="min-w-0 flex-1 basis-40 wrap-anywhere whitespace-pre-wrap text-ok">
        {t("browse.databases.create.done", { name })}
      </p>
      <div className="flex min-w-0 items-center justify-between gap-1 max-tablet:w-full">
        <Link ref={linkRef} to={path} className={buttonLook("primary", "min-w-0 max-w-[260px] px-4")}>
          <span className="truncate whitespace-pre">{t("browse.databases.create.open", { name })}</span>
        </Link>
        <Button variant="link" aria-label={t("browse.databases.create.close")} onClick={onClose} className="px-2.5">
          <X aria-hidden className="size-4" />
        </Button>
      </div>
    </div>
  );
}
