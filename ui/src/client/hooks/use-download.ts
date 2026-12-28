import { useMutation } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { type ApiError, send } from "@/client/api/request";
import { openTarget } from "@/client/transfer/save-file";

const PROGRESS_INTERVAL_MS = 100;

type Download = { name: string; url: string; init: RequestInit };
type SavedFile = { name: string; bytes: number };
type DownloadError = ApiError & { reason?: "cut" | "notSaved" };

const failure = (reason: DownloadError["reason"]) => Object.assign(new Error(), { reason });

export function useDownload() {
  const [bytes, setBytes] = useState<number>();
  const running = useRef<AbortController>(null);
  useEffect(() => () => running.current?.abort(), []);

  const save = async ({ name, url, init }: Download): Promise<SavedFile | null> => {
    setBytes(undefined);
    const target = await openTarget(name).catch(() => Promise.reject(failure("notSaved")));
    if (!target) return null;

    const controller = new AbortController();
    const { signal } = controller;
    running.current = controller;
    setBytes(0);
    try {
      const response = await send(url, { ...init, signal });
      const reader = response.body!.getReader();
      let received = 0;
      let shownAt = 0;
      for (;;) {
        const { done, value } = await reader.read().catch(() => Promise.reject(failure("cut")));
        if (done) break;
        await target.write(value).catch(() => Promise.reject(failure("notSaved")));
        received += value.length;
        if (performance.now() - shownAt < PROGRESS_INTERVAL_MS) continue;
        shownAt = performance.now();
        setBytes(received);
      }
      await target.finish().catch(() => Promise.reject(failure("notSaved")));
      return { name: target.name, bytes: received };
    } catch (error) {
      const isCancelled = signal.aborted;
      controller.abort();
      await target.discard();
      if (isCancelled) return null;
      throw error;
    }
  };

  const { mutate, reset, isPending, error, data } = useMutation<SavedFile | null, DownloadError, Download>({
    mutationFn: save,
  });

  return {
    isPending,
    bytes: isPending ? bytes : undefined,
    saved: data ?? undefined,
    error,
    start: (download: Download) => !isPending && mutate(download),
    reset,
    cancel: () => running.current?.abort(),
  };
}
