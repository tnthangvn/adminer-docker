import { useState, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/ui/primitives/input";
import { cn } from "@/ui/utils";

const MASK = "••••••••";

type PasswordInputProps = Omit<ComponentProps<typeof Input>, "type" | "value" | "onChange"> & {
  value: string | null;
  secretName: string;
  onValueChange: (value: string) => void;
  onReveal?: () => Promise<string>;
};

export function PasswordInput({ value, secretName, onValueChange, onReveal, className, ...props }: PasswordInputProps) {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [revealed, setRevealed] = useState<string | null>(null);
  const [isRevealing, setIsRevealing] = useState(false);

  const toggle = async () => {
    if (shown || value !== null || !onReveal) {
      setRevealed(null);
      setShown(!shown);
      return;
    }
    setIsRevealing(true);
    try {
      setRevealed(await onReveal());
      setShown(true);
    } catch {
      setShown(false);
    } finally {
      setIsRevealing(false);
    }
  };

  const change = (next: string) => {
    onValueChange(value === null && revealed === null ? next.replaceAll("•", "") : next);
    setRevealed(null);
  };

  return (
    <span className="relative block">
      <Input
        type={shown ? "text" : "password"}
        className={cn("pr-15", className)}
        value={value ?? revealed ?? MASK}
        onChange={(event) => change(event.target.value)}
        {...props}
      />
      <button
        type="button"
        aria-label={t(shown ? "connect.hideSecret" : "connect.showSecret", { name: secretName })}
        disabled={isRevealing}
        onClick={toggle}
        className="absolute inset-y-px right-px w-14 rounded-[5px] text-sm text-link not-disabled:hover:underline disabled:opacity-60 tablet:text-xs"
      >
        {t(shown ? "connect.hide" : "connect.show")}
      </button>
    </span>
  );
}
