import { ErrorCode } from "@/client/api/generated/model";
import type { ApiError } from "@/client/api/request";

const knownCodes: readonly string[] = Object.values(ErrorCode);

function isErrorCode(code: unknown): code is ErrorCode {
  return typeof code === "string" && knownCodes.includes(code);
}

export function errorCodeOf(error: ApiError): ErrorCode | undefined {
  if (error.status === undefined) return undefined;
  const code = error.info?.error?.code;
  return isErrorCode(code) ? code : ErrorCode.INTERNALUNEXPECTED;
}
