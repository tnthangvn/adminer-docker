import type { ReactNode } from "react";

type ToggleTextProps = { isPressed?: boolean; onPress: () => void; children: ReactNode };

export function ToggleText({ isPressed, onPress, children }: ToggleTextProps) {
  return (
    <button
      type="button"
      aria-pressed={isPressed}
      onClick={onPress}
      className="h-9 rounded-[4px] border border-transparent px-2 text-xs text-muted hover:text-fg aria-pressed:border-edge aria-pressed:bg-raise aria-pressed:text-fg desktop:h-6 desktop:px-1.5 desktop:text-[11px]"
    >
      {children}
    </button>
  );
}
