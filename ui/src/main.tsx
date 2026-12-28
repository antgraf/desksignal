import "./styles.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { AssistantApp } from "./AssistantApp";
import { initializeTheme } from "./theme";

const assistant = new URLSearchParams(window.location.search).get("view") === "assistant";

void initializeTheme(assistant).then(() => {
  createRoot(document.getElementById("root")!).render(
    <StrictMode>{assistant ? <AssistantApp /> : <App />}</StrictMode>,
  );
});
