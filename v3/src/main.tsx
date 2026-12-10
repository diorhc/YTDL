import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./assets/globals.css";
import { i18nReady } from "./i18n";

async function bootstrap() {
  // Browser preview mode: mock the Tauri backend when running `npm run dev`
  // in a regular browser. Stripped from production builds.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    const { installDevMock } = await import("./lib/devMock");
    installDevMock();
  }
  await i18nReady;

  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}

void bootstrap();
