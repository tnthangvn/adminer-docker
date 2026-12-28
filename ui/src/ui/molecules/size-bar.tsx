import type { ReactNode } from "react";

type SizeBarProps = { bytes: number; largestBytes: number; children: ReactNode };

export function SizeBar({ bytes, largestBytes, children }: SizeBarProps) {
  return (
    <span className="flex items-center gap-2.5">
      <span className="tablet:w-[62px] tablet:shrink-0">{children}</span>
      <span aria-hidden className="h-1.5 flex-1 overflow-hidden rounded-[3px] bg-raise max-tablet:hidden">
        <span
          className="block h-full rounded-[3px] bg-wire"
          style={{ width: `${largestBytes ? (bytes / largestBytes) * 100 : 0}%` }}
        />
      </span>
    </span>
  );
}
