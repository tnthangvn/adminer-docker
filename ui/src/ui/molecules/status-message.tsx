import type { ReactNode } from "react";

type StatusMessageProps = { title: string; children: ReactNode; action?: ReactNode };

export function StatusMessage({ title, children, action }: StatusMessageProps) {
  return (
    <section className="flex max-w-[60ch] flex-col items-start gap-2">
      <h1 className="text-lg font-semibold">{title}</h1>
      <p className="text-muted">{children}</p>
      {action && <div className="mt-2">{action}</div>}
    </section>
  );
}
