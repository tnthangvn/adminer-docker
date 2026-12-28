import type { ReactNode } from "react";

type ConnectTemplateProps = { title: string; note: string; preferences: ReactNode; children: ReactNode };

export function ConnectTemplate({ title, note, preferences, children }: ConnectTemplateProps) {
  return (
    <main className="flex min-h-dvh justify-center px-4 py-5 tablet:items-center tablet:py-8">
      <div className="w-full max-w-[920px]">
        <h1 className="mb-5 text-[22px] font-semibold">{title}</h1>
        {children}
        <div className="mt-3.5 flex flex-wrap items-center gap-x-4 gap-y-2">
          <p className="text-xs text-muted">{note}</p>
          <div className="flex flex-wrap items-center gap-4 tablet:ml-auto">{preferences}</div>
        </div>
      </div>
    </main>
  );
}
