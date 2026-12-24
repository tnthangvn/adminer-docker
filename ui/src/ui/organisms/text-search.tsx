import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "react-router";
import { useSearchText } from "@/client/api/generated/browse/browse";
import type { TextMatch } from "@/client/api/generated/model";
import { formatNumber } from "@/client/format";
import { useLocale } from "@/client/hooks/use-locale";
import { tablePath } from "@/client/paths";
import { writeTableView } from "@/client/table-data/table-view";
import { EmptyState } from "@/ui/molecules/empty-state";
import { RequestError } from "@/ui/organisms/request-error";
import { Button } from "@/ui/primitives/button";
import { Input } from "@/ui/primitives/input";

export const MIN_SEARCH_LENGTH = 2;
const LIMIT_PER_TABLE = 100;
const KEEP_RESULTS_MS = 5 * 60 * 1000;

type TextSearchFormProps = { text: string; isDisabled: boolean; onSearch: (text: string) => void };

export function TextSearchForm({ text: searched, isDisabled, onSearch }: TextSearchFormProps) {
  const { t } = useTranslation();
  const [text, setText] = useState(searched);
  const wanted = text.trim();

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (wanted.length >= MIN_SEARCH_LENGTH) onSearch(wanted);
      }}
      className="flex w-full gap-2 tablet:w-auto"
    >
      <Input
        type="search"
        aria-label={t("browse.search.label")}
        placeholder={t("browse.search.label")}
        value={text}
        disabled={isDisabled}
        onChange={(event) => setText(event.target.value)}
        className="tablet:w-[260px]"
      />
      <Button type="submit" className="shrink-0 desktop:h-[34px]" disabled={wanted.length < MIN_SEARCH_LENGTH}>
        {t("browse.search.submit")}
      </Button>
    </form>
  );
}

type TextMatchListProps = {
  address: { connectionId: string; database: string; schema: string };
  text: string;
  onClose: () => void;
};

export function TextMatchList({ address, text, onClose }: TextMatchListProps) {
  const { t } = useTranslation();
  const { locale } = useLocale();
  const { connectionId, database, schema } = address;
  const { data, error, isFetching, refetch } = useSearchText(
    connectionId,
    database,
    schema,
    { text, limitPerTable: LIMIT_PER_TABLE },
    { query: { staleTime: KEEP_RESULTS_MS, refetchOnWindowFocus: false } },
  );
  const close = <Button onClick={onClose}>{t("browse.search.close")}</Button>;

  if (error) {
    return (
      <div className="flex flex-col items-start gap-3 p-4 tablet:p-5">
        <RequestError error={error} title={t("browse.search.failed")} retrying={isFetching} onRetry={() => refetch()} />
        {close}
      </div>
    );
  }
  if (!data) {
    return (
      <div role="status" className="flex flex-col items-start gap-3 p-4 tablet:p-5">
        <p>{t("browse.search.running", { text })}</p>
        <div className="h-[3px] w-60 overflow-hidden rounded-[2px] bg-edge">
          <div className="h-full w-2/5 bg-amber motion-safe:animate-slide motion-reduce:w-full" />
        </div>
        {close}
      </div>
    );
  }

  const countText = ({ count }: TextMatch) =>
    count < LIMIT_PER_TABLE ? formatNumber(count, locale) : `${formatNumber(LIMIT_PER_TABLE, locale)}+`;

  return (
    <div className="flex flex-col items-start gap-4 p-4 tablet:p-5">
      {data.matches.length === 0 ? (
        <EmptyState title={t("browse.search.none", { text })} action={close}>
          {t("browse.search.noneHint")}
        </EmptyState>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            <h2 className="text-[15px] font-semibold wrap-anywhere">{t("browse.search.found", { text })}</h2>
            {close}
          </div>
          <ul className="w-full max-w-[720px] divide-y divide-rule overflow-hidden rounded-lg border border-edge bg-panel">
            {data.matches.map((match) => (
              <li key={`${match.table}/${match.column}`}>
                <Link
                  to={
                    tablePath({ ...address, table: match.table }) +
                    writeTableView({
                      filters: [{ column: match.column, op: "contains", value: text }],
                      sorts: [],
                      page: 1,
                      limit: 100,
                    })
                  }
                  className="flex min-h-11 items-center gap-3 px-4 py-1.5 font-mono text-xs -outline-offset-2! hover:bg-raise desktop:min-h-9"
                >
                  <span className="min-w-0 flex-1 wrap-anywhere">
                    <span className="text-link">{match.table}</span> <span className="text-muted">{match.column}</span>
                  </span>
                  <span className="shrink-0 text-num">
                    {countText(match)} <span className="text-muted">{t("browse.tables.rowsUnit")}</span>
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </>
      )}
      {data.skipped.length > 0 && (
        <p className="max-w-[720px] text-xs wrap-anywhere text-muted">
          {t("browse.search.skipped", { tables: data.skipped.join(", ") })}
        </p>
      )}
    </div>
  );
}
