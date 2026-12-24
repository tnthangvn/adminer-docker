import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { writeClipboard } from "@/client/write-clipboard";
import { Button } from "@/ui/primitives/button";

const MESSAGE_MS = 2500;

export function SqlBlock({ title, sql }: { title: string; sql: string }) {
  const { t } = useTranslation();
  const id = useId();
  const [result, setResult] = useState<"copied" | "copyFailed" | null>(null);

  useEffect(() => {
    if (result !== "copied") return;
    const timer = setTimeout(() => setResult(null), MESSAGE_MS);
    return () => clearTimeout(timer);
  }, [result]);

  const copy = async () => {
    try {
      await writeClipboard(sql);
      setResult("copied");
    } catch {
      setResult("copyFailed");
    }
  };

  return (
    <section aria-labelledby={id}>
      <div className="mb-2 flex flex-wrap items-center gap-3">
        <h2 id={id} className="text-[13px] font-semibold">
          {title}
        </h2>
        <Button aria-describedby={id} onClick={() => void copy()}>
          {t("structure.copy")}
        </Button>
        <span role="status" className="text-xs text-muted">
          {result && t(`structure.${result}`)}
        </span>
      </div>
      <pre className="rounded-[7px] border border-edge bg-panel px-4 py-3 font-mono text-xs leading-5 whitespace-pre-wrap wrap-anywhere">
        {sql}
      </pre>
    </section>
  );
}
