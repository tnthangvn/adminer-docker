import type { ReactNode } from "react";

type PasswordTemplateProps = { title: string; note: string; preferences: ReactNode; children: ReactNode };

export function PasswordTemplate({ title, note, preferences, children }: PasswordTemplateProps) {
  return (
    <main className="flex min-h-dvh justify-center px-4 py-5 tablet:items-center tablet:py-8">
      <div className="w-full max-w-[400px]">
        <h1 className="mb-1.5 text-[22px] font-semibold">{title}</h1>
        <p className="mb-5 text-muted">{note}</p>
        <div className="rounded-lg border border-edge bg-panel p-5">{children}</div>
        <div className="mt-3.5 flex flex-wrap items-center gap-4">{preferences}</div>
      </div>
    </main>
  );
}
