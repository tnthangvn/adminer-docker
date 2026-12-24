import type { ReactNode } from "react";

type ConnectTemplateProps = { title: string; footer: ReactNode; children: ReactNode };

export function ConnectTemplate({ title, footer, children }: ConnectTemplateProps) {
  return (
    <main className="flex min-h-dvh justify-center px-4 py-5 tablet:items-center tablet:py-8">
      <div className="w-full max-w-[560px]">
        <h1 className="mb-5 text-[22px] font-semibold">{title}</h1>
        <div className="rounded-lg border border-edge bg-panel px-4 py-5 tablet:px-6 tablet:pb-6">{children}</div>
        <div className="mt-3.5 flex flex-wrap items-center justify-end gap-x-4 gap-y-2">{footer}</div>
      </div>
    </main>
  );
}
