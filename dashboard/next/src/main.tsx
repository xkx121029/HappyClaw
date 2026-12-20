import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./design/tokens.css";
import "./design/base.css";
import "./design/ui.css";
import "./design/shell.css";
import { initI18n } from "./i18n";
import { initTheme } from "./stores/theme";
import { registerSW } from "./lib/sw";
import App from "./App";

initTheme();
void registerSW();

void initI18n().then(() => {
  const host = document.getElementById("root");
  if (!host) return;
  createRoot(host).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
