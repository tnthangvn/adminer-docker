import { useTranslation } from "react-i18next";
import { useParams } from "react-router";
import { RedisDatabases } from "@/ui/organisms/redis/redis-databases";

export function RedisDatabasesPage() {
  const { t } = useTranslation();
  const { connectionId = "" } = useParams();

  return (
    <div className="mx-auto flex w-full max-w-[560px] flex-col gap-3 p-4 tablet:py-8">
      <h1 className="text-lg font-semibold">{t("redis.databases.title")}</h1>
      <RedisDatabases key={connectionId} connectionId={connectionId} />
    </div>
  );
}
