type PickedFile = FileSystemFileHandle & { remove?: () => Promise<void> };
type PickerOptions = { suggestedName: string; startIn?: "downloads" };
type FilePicker = (options: PickerOptions) => Promise<PickedFile>;

export type SaveTarget = {
  name: string;
  write: (chunk: Uint8Array<ArrayBuffer>) => Promise<void>;
  finish: () => Promise<void>;
  discard: () => Promise<void>;
};

const RELEASE_AFTER_MS = 60_000;
const ignore = () => undefined;

export function downloadBlob(name: string, blob: Blob) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), RELEASE_AFTER_MS);
}

function openMemory(name: string): SaveTarget {
  let chunks: Uint8Array<ArrayBuffer>[] = [];
  return {
    name,
    write: async (chunk) => void chunks.push(chunk),
    finish: async () => downloadBlob(name, new Blob(chunks)),
    discard: async () => void (chunks = []),
  };
}

async function openDisk(file: PickedFile): Promise<SaveTarget> {
  const isNew = (await file.getFile()).size === 0;
  const writable = await file.createWritable();
  return {
    name: file.name,
    write: (chunk) => writable.write(chunk),
    finish: () => writable.close(),
    discard: async () => {
      await writable.abort().catch(ignore);
      if (isNew) await file.remove?.().catch(ignore);
    },
  };
}

async function pickFile(picker: FilePicker, suggestedName: string): Promise<PickedFile> {
  try {
    return await picker.call(window, { suggestedName, startIn: "downloads" });
  } catch (error) {
    if ((error as Error).name !== "TypeError") throw error;
    return picker.call(window, { suggestedName });
  }
}

export async function openTarget(name: string): Promise<SaveTarget | null> {
  const { showSaveFilePicker } = window as { showSaveFilePicker?: FilePicker };
  if (!showSaveFilePicker) return openMemory(name);
  try {
    return await openDisk(await pickFile(showSaveFilePicker, name));
  } catch (error) {
    const reason = (error as DOMException).name;
    if (reason === "AbortError") return null;
    if (reason === "SecurityError") return openMemory(name);
    throw error;
  }
}
