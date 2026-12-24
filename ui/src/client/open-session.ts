import { captureAccessToken, storeAccessToken, takeFromAddress } from "@/client/access-token";
import { exchangeSessionCode } from "@/client/api/generated/setting/setting";

export async function openSession(): Promise<boolean> {
  if (captureAccessToken()) return true;
  const code = takeFromAddress("code");
  if (!code) return false;
  try {
    storeAccessToken((await exchangeSessionCode({ code })).token);
  } catch {
    return true;
  }
  return true;
}
