import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "@/app";
import { captureAccessToken } from "@/client/access-token";
import "@/client/i18n";
import "@/index.css";

captureAccessToken();
window.addEventListener("hashchange", () => {
  if (captureAccessToken()) location.reload();
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
