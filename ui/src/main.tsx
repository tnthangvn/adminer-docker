import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "@/app";
import "@/client/i18n";
import { openSession } from "@/client/open-session";
import "@/index.css";

window.addEventListener("hashchange", async () => {
  if (await openSession()) location.reload();
});

void openSession().then(() => {
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
