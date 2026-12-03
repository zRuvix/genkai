import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import "./styles.css";
import logo from "./assets/logo.png";

// Favicon from the bundled logo (a data URI), so the single-file page needs no extra files.
const icon = Object.assign(document.createElement("link"), { rel: "icon", type: "image/png", href: logo });
document.head.appendChild(icon);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
