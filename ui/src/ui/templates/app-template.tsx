import type { ReactNode } from "react";
import { cn } from "@/ui/utils";

type AppTemplateProps = { header: ReactNode; hasNav: boolean; children: ReactNode };

export function AppTemplate({ header, hasNav, children }: AppTemplateProps) {
  return (
    <div className={cn("flex h-dvh flex-col overflow-hidden", hasNav && "max-tablet:pb-[60px]")}>
      {header}
      <main className="flex min-h-0 flex-1 flex-col overflow-auto">{children}</main>
    </div>
  );
}
