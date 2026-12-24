import type { ReactNode } from "react";

export function AppTemplate({ header, children }: { header: ReactNode; children: ReactNode }) {
  return (
    <div className="flex h-dvh flex-col overflow-hidden">
      {header}
      <main className="min-h-0 flex-1 overflow-auto p-4 tablet:p-5">{children}</main>
    </div>
  );
}
