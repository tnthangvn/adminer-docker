import { ErrorDetail } from "@/ui/molecules/error-detail";

export type Failure = { name: string; text?: string; detail?: string | null };

export function Failures({ failures, label }: { failures: Failure[]; label: (names: string) => string }) {
  const causeOf = ({ text, detail }: Failure) => JSON.stringify([text, detail]);
  const causes = new Map(failures.map((failure) => [causeOf(failure), failure]));

  return [...causes].map(([cause, { text, detail }]) => {
    const names = failures.filter((failure) => causeOf(failure) === cause).map(({ name }) => name);
    return (
      <div key={cause}>
        {label(names.join(", "))} {text}
        <ErrorDetail>{detail}</ErrorDetail>
      </div>
    );
  });
}
