const ARCHIVE = [0x50, 0x47, 0x44, 0x4d, 0x50];
const GZIP = [0x1f, 0x8b];
const FIRST_PART = 4 * 1024 ** 2;
const LONGER_PART = 64 * 1024 ** 2;

const startsWith = (bytes: Uint8Array, start: number[]) => start.every((byte, index) => bytes[index] === byte);

export async function mayBeArchive(file: File): Promise<boolean> {
  if (!/\.sql(?:\.gz)?$/i.test(file.name)) return true;
  const start = new Uint8Array(await file.slice(0, ARCHIVE.length).arrayBuffer());
  return startsWith(start, ARCHIVE) || startsWith(start, GZIP);
}

export async function readStart<T extends { complete: boolean }>(
  file: File,
  read: (part: Blob) => Promise<T | null>,
): Promise<T | null> {
  const found = await read(file.slice(0, FIRST_PART));
  if (!found || found.complete || file.size <= FIRST_PART) return found;
  return read(file.slice(0, LONGER_PART));
}
