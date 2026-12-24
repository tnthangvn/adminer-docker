import type { LucideIcon } from "lucide-react";

type ToggleButtonProps = {
  icon: LucideIcon;
  label: string;
  pressed: boolean;
  onPress: () => void;
};

export function ToggleButton({ icon: Icon, label, pressed, onPress }: ToggleButtonProps) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={pressed}
      title={label}
      onClick={onPress}
      className="flex size-11 items-center justify-center rounded-[5px] border border-transparent text-muted hover:text-fg aria-pressed:border-edge aria-pressed:bg-raise aria-pressed:text-fg motion-safe:transition-colors tablet:h-9 tablet:w-10 desktop:h-6 desktop:w-7"
    >
      <Icon aria-hidden className="size-4 desktop:size-3.5" />
    </button>
  );
}
