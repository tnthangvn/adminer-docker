import { useState, type SubmitEvent } from "react";
import { useTranslation } from "react-i18next";
import { RedisKeyType } from "@/client/api/redis";
import { SearchSelect } from "@/ui/molecules/search-select";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";

type KeyFilterProps = {
  search: string;
  type: RedisKeyType | null;
  onSearch: (search: string) => void;
  onType: (type: RedisKeyType | null) => void;
};

export function KeyFilter({ search, type, onSearch, onType }: KeyFilterProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(search);

  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    onSearch(text);
  };

  return (
    <>
      <form role="search" onSubmit={submit} className="flex gap-2 max-tablet:w-full">
        <Input
          type="search"
          aria-label={t("redis.keys.search")}
          placeholder={t("redis.keys.searchHint")}
          value={text}
          onChange={(event) => setText(event.target.value)}
          className="tablet:w-[240px]"
        />
        <Button type="submit" className="shrink-0 desktop:h-[34px]">
          {t("redis.keys.submit")}
        </Button>
      </form>
      <div className="max-tablet:flex-1 tablet:w-36">
        <SearchSelect<RedisKeyType | "">
          aria-label={t("redis.keys.type")}
          value={type ?? ""}
          options={[
            { value: "", label: t("redis.keys.anyType") },
            ...Object.values(RedisKeyType).map((name) => ({ value: name, label: t(`redis.type.${name}`) })),
          ]}
          onChange={(name) => onType(name || null)}
        />
      </div>
    </>
  );
}
