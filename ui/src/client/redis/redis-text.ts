import type { RedisText } from "@/client/api/redis";

export const idOf = ({ encoding, text }: RedisText) => `${encoding}:${text}`;

export function textOf(id: string | null): RedisText | undefined {
  const [, encoding, text] = /^(utf8|base64):(.*)$/s.exec(id ?? "") ?? [];
  return encoding && text !== undefined ? { encoding: encoding as RedisText["encoding"], text } : undefined;
}
