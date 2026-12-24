export async function writeClipboard(text: string): Promise<void> {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);

  let isWritten = false;
  const fill = (event: ClipboardEvent) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    event.clipboardData?.setData("text/plain", text);
    isWritten = event.clipboardData !== null;
  };
  const holder = document.createElement("span");
  holder.textContent = ".";
  holder.style.cssText = "position: fixed; top: 0; opacity: 0; user-select: text";
  document.body.append(holder);
  document.addEventListener("copy", fill, { capture: true });
  try {
    getSelection()?.selectAllChildren(holder);
    if (!document.execCommand("copy") || !isWritten) throw new Error("The browser refused to copy");
  } finally {
    document.removeEventListener("copy", fill, { capture: true });
    getSelection()?.removeAllRanges();
    holder.remove();
  }
}
