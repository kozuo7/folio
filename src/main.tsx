import React from "react";
import ReactDOM from "react-dom/client";
// The one editorial face, bundled locally (SIL OFL). No remote fonts.
import "@fontsource-variable/newsreader/opsz.css";
import "./styles.css";
import App from "./App";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
