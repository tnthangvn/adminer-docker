import { useState, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

export function PasswordInput({ className, ...props }: Omit<ComponentProps<typeof Input>, "type">) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);

  return (
    <span className="relative block">
      <Input type={shown ? "text" : "password"} className={cn("pr-15", className)} {...props} />
      <button
        type="button"
        aria-label={t(shown ? "connect.hidePassword" : "connect.showPassword")}
        onClick={() => setShown(!shown)}
        className="absolute inset-y-px right-px w-14 rounded-[5px] text-sm text-link hover:underline tablet:text-xs"
      >
        {t(shown ? "connect.hide" : "connect.show")}
      </button>
    </span>
  );
}
