import { readAccessToken } from "@/client/access-token";
import { type ApiError, failureOf, parseJson } from "@/client/api/request";

type UploadOptions = { signal: AbortSignal; onProgress: (sentBytes: number) => void };

const UNREADABLE = { error: { code: "IMPORT.UNREADABLE" } };

export function upload<T>(url: string, file: Blob, { signal, onProgress }: UploadOptions): Promise<T> {
  return new Promise((resolve, reject: (error: ApiError) => void) => {
    const token = readAccessToken();
    const xhr = new XMLHttpRequest();
    xhr.open("POST", url);
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    if (token) xhr.setRequestHeader("Authorization", `Bearer ${token}`);
    xhr.upload.onprogress = ({ loaded }) => onProgress(loaded);
    xhr.onload = () => {
      const isOk = xhr.status >= 200 && xhr.status < 300;
      if (isOk) resolve(parseJson(xhr.responseText));
      else reject(failureOf(xhr.status, xhr.responseText, token));
    };
    xhr.onerror = () => {
      const canRead = file.slice(0, 1).arrayBuffer();
      canRead.then(
        () => reject(new Error()),
        () => reject(Object.assign(new Error(), { status: 0, info: UNREADABLE as ApiError["info"] })),
      );
    };
    xhr.onabort = () => reject(new Error());
    signal.addEventListener("abort", () => xhr.abort());
    xhr.send(file);
  });
}
