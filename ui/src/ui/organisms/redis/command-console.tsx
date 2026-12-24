import { useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { errorCodeOf } from "@/client/api/error-code";
import { useGetConnection } from "@/client/api/generated/connection/connection";
import { useRunRedisCommand } from "@/client/api/redis";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import type { RedisAddress } from "@/client/hooks/use-redis-keys";
import { ConfirmDialog } from "@/ui/molecules/confirm-dialog";
import { RedisError } from "@/ui/organisms/redis/redis-error";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";

const DANGERS = ["flushall", "flushdb", "shutdown"] as const;

function dangerOf(command: string) {
  const name = command.split(/\s/, 1)[0]?.replaceAll(/["']/g, "").toLowerCase();
  return DANGERS.find((danger) => danger === name);
}

export function CommandConsole({ address }: { address: RedisAddress }) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const [text, setText] = useState("");
  const { mutate, isPending, error, data } = useRunRedisCommand({ mutation: { gcTime: 0 } });
  const { data: connection } = useGetConnection(address.connectionId);
  const [isAsking, setIsAsking] = useState(false);
  const command = text.trim();
  const danger = dangerOf(command);

  const run = () => {
    setIsAsking(false);
    mutate({ ...address, data: { command } });
  };
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (!command || isPending) return;
    if (danger) setIsAsking(true);
    else run();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col [font-variant-ligatures:none]">
      <form onSubmit={submit} className="flex shrink-0 flex-col gap-2 border-b border-edge px-4 py-3 tablet:px-5">
        <h1 className="text-lg font-semibold">{t("redis.command.title")}</h1>
        <div className="flex gap-2">
          <Input
            autoFocus
            aria-label={t("redis.command.label")}
            placeholder={t("redis.command.hint")}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
          <Button
            type="submit"
            variant="primary"
            disabled={!command || isPending}
            className="shrink-0 desktop:h-[34px]"
          >
            {t(isPending ? "redis.command.running" : "redis.command.run")}
          </Button>
        </div>
        <p className="text-xs text-muted">{t("redis.command.note", { index: address.database })}</p>
      </form>
      <div aria-live="polite" aria-busy={isPending} className="min-h-0 flex-1 overflow-auto px-4 py-3 tablet:px-5">
        {error &&
          (errorCodeOf(error) === "REQUEST.INVALID" ? (
            <p role="alert" className="text-xs text-bin">
              {t("redis.command.invalid")}
            </p>
          ) : (
            <RedisError error={error} />
          ))}
        {data && (
          <>
            <h2 className="text-xs text-muted">
              {t("redis.command.reply")}, {t("redis.command.time", { value: formatNumber(data.elapsedMs, locale) })}
            </h2>
            <pre className="mt-1.5 font-mono text-xs wrap-anywhere whitespace-pre-wrap max-tablet:text-sm">
              {data.reply}
            </pre>
          </>
        )}
      </div>
      {isAsking && danger && (
        <ConfirmDialog
          title={t("redis.command.ask.title", { name: danger.toUpperCase() })}
          description={t(`redis.command.ask.${danger}`, { server: connection?.server, index: address.database })}
          action={t("redis.command.ask.confirm")}
          cancel={t("redis.command.ask.cancel")}
          isDangerous
          onConfirm={run}
          onCancel={() => setIsAsking(false)}
        />
      )}
    </div>
  );
}
