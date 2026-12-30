import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Folder, Item } from "./workspaceModel";
import { WorkspaceTree } from "./WorkspaceTree";
import "./preview.css";

type Layer = "menu" | "details";

export function useLayout() {
  const root = useRef<HTMLDivElement>(null);
  const center = useRef<HTMLElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const trigger = useRef<HTMLElement | null>(null);
  const [layer, setLayer] = useState<Layer>();
  useLayoutEffect(() => {
    const resize = () => setLayer(current =>
      window.innerWidth >= (current === "menu" ? 760 : 1080) ? undefined : current);
    window.addEventListener("resize", resize);
    return () => {
      window.removeEventListener("resize", resize);
    };
  }, []);

  useLayoutEffect(() => {
    if (!layer) {
      trigger.current?.focus();
      trigger.current = null;
    }
    if (layer) root.current?.querySelector<HTMLButtonElement>("[data-open] button")?.focus();
  }, [layer]);

  function show(layer: Layer) {
    trigger.current = document.activeElement as HTMLElement;
    setLayer(layer);
  }

  function dismiss() {
    setLayer(undefined);
  }

  const focusRequest = useRef<{ selector: string; scroll: number } | null>(null);
  function focusBody(selector: string, scroll = 0) {
    focusRequest.current = { selector, scroll };
  }

  useLayoutEffect(() => {
    const request = focusRequest.current;
    if (!request || !center.current) return;
    focusRequest.current = null;
    center.current.scrollTop = request.scroll;
    center.current.querySelector<HTMLElement>(request.selector)?.focus({ preventScroll: true });
  });

  return { root, center, search, layer, trigger, show, dismiss, focusBody };
}

type FrameProps = {
  layout: ReturnType<typeof useLayout>;
  nodes: Folder[];
  selected: string;
  query: string;
  onSearch: (value: string) => void;
  navigate: (id: string) => void;
  open: (item: Item, group: string) => void;
  back: () => void;
  assistant: () => void;
  settings: () => void;
  exit?: () => void;
  children: ReactNode;
  details: ReactNode;
  footer: ReactNode;
};

export function WorkspaceFrame({
  layout, nodes, selected, query, onSearch, navigate, open, back,
  assistant, settings, exit, children, details, footer,
}: FrameProps) {
  const { root, center, search, layer, trigger, show, dismiss } = layout;
  // Actions can remove their own button. Keep shortcuts available when focus
  // falls back to the document, but never intercept another dialog's keys.
  useLayoutEffect(() => {
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  });

  function keyboard(event: KeyboardEvent) {
    if (!root.current?.offsetWidth || (!exit && document.querySelector("dialog[open]"))) return;
    if (event.key === "Escape" && layer) {
      event.preventDefault();
      dismiss();
    } else if (event.key === "Escape" && exit) {
      event.preventDefault();
      exit();
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (query && document.activeElement === search.current) onSearch("");
      else back();
    } else if (event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      if (layer) dismiss();
      else back();
    } else if (event.ctrlKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      dismiss();
      if (layer) trigger.current = search.current;
      else search.current?.select();
    } else if (event.key === "F6") {
      event.preventDefault();
      const regions = [...root.current!.querySelectorAll<HTMLElement>("[data-region]")]
        .filter(region => region.offsetWidth && !region.inert);
      const index = regions.findIndex(region => region.contains(document.activeElement));
      const region = regions[(index + (event.shiftKey ? -1 : 1) + regions.length) % regions.length];
      const targets = region?.querySelectorAll<HTMLElement>("button:enabled:not([tabindex='-1']), input, h1");
      if (targets) [...targets].find(target => target.offsetWidth)?.focus();
    }
  }


  return (
    <div ref={root} className="workspace preview">
      <header data-region inert={!!layer}>
        <button className="pv-menu" onClick={() => show("menu")}>☰ Menu</button>
        <div className="pv-brand">
          <svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">
            <rect width="32" height="32" rx="9" fill="var(--primary)" />
            <path d="M8 8h16v16H8z M8 17h4l2 3 3-10 2 6h5" fill="none" stroke="var(--on-primary)" strokeWidth="1.6" />
          </svg>
          DeskSignal
        </div>
        {exit && <span className="pv-badge">Preview</span>}
        <label className="pv-search">
          <svg width="21" height="21" viewBox="0 0 22 22" fill="none" stroke="currentColor" aria-hidden="true">
            <circle cx="14" cy="8" r="6" /><path d="M10 12L2 20" />
          </svg>
          <input type="search" ref={search} placeholder={exit ? "Search all sources" : "Search loaded items"}
            aria-label={exit ? "Search preview" : "Search loaded items"}
            value={query} onChange={event => onSearch(event.target.value)} />
          <kbd>Ctrl K</kbd>
        </label>
        <button className="pv-ask" onClick={assistant}>Ask assistant</button>
        <button className="pv-details" onClick={() => show("details")}>Details</button>
        <button title="Settings" aria-label="Open settings" onClick={settings}>⚙</button>
        {exit && <button onClick={exit}>Exit preview</button>}
      </header>
      {layer && <div className="pv-shade" onClick={dismiss} />}
      <nav data-region aria-label="Folders" data-open={layer === "menu" || undefined} inert={layer === "details"}>
        {layer === "menu" && <button className="pv-close" onClick={dismiss}>Close menu ×</button>}
        <WorkspaceTree nodes={nodes} selected={query.trim() ? "" : selected} navigate={navigate} open={open} />
      </nav>
      <main ref={center} data-region inert={!!layer}>
        {children}
      </main>
      <aside data-region aria-label="Details" data-open={layer === "details" || undefined} inert={layer === "menu"}>
        {layer === "details" && <button className="pv-close" onClick={dismiss}>Close details ×</button>}
        {details}
      </aside>
      <footer inert={!!layer}>{footer}</footer>
    </div>
  );
}
