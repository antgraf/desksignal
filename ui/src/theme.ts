import { useLayoutEffect, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const dark = window.matchMedia("(prefers-color-scheme: dark)");
const systemTheme = () => dark.matches ? "dark" : "light";

function subscribe(update: () => void) {
  dark.addEventListener("change", update);
  return () => dark.removeEventListener("change", update);
}

export function useSystemTheme() {
  return useSyncExternalStore(subscribe, systemTheme);
}

let preference: string;

function applyTheme(value: string) {
  preference = value;
  document.documentElement.dataset.theme =
    preference === "light" || preference === "dark" ? preference : systemTheme();
}

// Register before loading the saved value so a concurrent save wins over a late read.
export async function initializeTheme(assistant: boolean) {
  if (assistant) {
    await listen<string>("theme-changed", event => applyTheme(event.payload)).catch(() => {});
  }
  const saved = await invoke<string>("get_theme").catch(() => "system");
  applyTheme(preference ?? saved);
  subscribe(() => applyTheme(preference));
}

export function useThemePreview(value: string | boolean | undefined) {
  useLayoutEffect(() => {
    if (typeof value === "string") applyTheme(value);
  }, [value]);
}
