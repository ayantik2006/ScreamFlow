import React from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "@fontsource/instrument-serif/latin-400-italic.css";
import "./styles/app.css";
import "./meetings/meetings.css";

createRoot(document.getElementById("root")!).render(<App />);
