import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";

// Fontes do visual (vão dentro do app: nada é buscado na internet).
// Inter no texto e nos títulos (a mais próxima da Segoe UI Variable do Windows 11) e
// Source Code Pro em caminhos e códigos, como no design system do Stitch.
import "@fontsource/inter/latin-400.css";
import "@fontsource/inter/latin-ext-400.css";
import "@fontsource/inter/latin-500.css";
import "@fontsource/inter/latin-ext-500.css";
import "@fontsource/inter/latin-600.css";
import "@fontsource/inter/latin-ext-600.css";
import "@fontsource/inter/latin-700.css";
import "@fontsource/inter/latin-ext-700.css";
import "@fontsource/source-code-pro/latin-500.css";
import "@fontsource/source-code-pro/latin-ext-500.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
