import type { ApiError } from "@/client/api/request";
import { useErrorText } from "@/client/hooks/use-error-text";
import { ErrorDetail } from "@/ui/molecules/error-detail";

export function MutationError({ error }: { error: ApiError }) {
  const errorText = useErrorText();
  return (
    <div role="alert" className="text-xs text-bin">
      {errorText(error)}
      <ErrorDetail>{error.info?.error?.message}</ErrorDetail>
    </div>
  );
}
