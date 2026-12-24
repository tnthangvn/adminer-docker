import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@/client/i18n";
import { AppProviders } from "@/client/providers/app-providers";
import "@/index.css";
import { HomePage } from "@/pages/home-page";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <AppProviders>
      <HomePage />
    </AppProviders>
  </StrictMode>,
);
