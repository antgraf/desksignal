import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { AssistantApp } from "./AssistantApp";
import "./styles.css";

const assistant = new URLSearchParams(window.location.search).get("view") === "assistant";

createRoot(document.getElementById("root")!).render(
  <StrictMode>{assistant ? <AssistantApp /> : <App />}</StrictMode>,
);
