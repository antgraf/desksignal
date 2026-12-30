import { useState, type KeyboardEvent } from "react";
import { type Folder, type Item } from "./workspaceModel";
import "./preview-tree.css";

const icons: Record<string, string> = {
  today: "M9 1v2m0 12v2M1 9h2m12 0h2M3 3l1.5 1.5m9 9L15 15M3 15l1.5-1.5m9-9L15 3M13 9a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z",
  unread: "M1 4h16v10H1z M1 4l8 5 8-5",
  mail: "M1 4h16v10H1z M1 4l8 5 8-5",
  texts: "M1 2h16v11H7l-4 4v-4H1z",
  connections: "M7 4h7a3 3 0 0 1 0 6h-2M11 14H4a3 3 0 1 1 0-6h2M6 9h6",
  rules: "M2 3h14l-5 6v6l-4 1V9z",
  settings: "M2 5h3m4 0h7M2 13h7m4 0h3M9 5a2 2 0 1 1-4 0 2 2 0 1 1 4 0M13 13a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  voicemail: "M1 6a4 4 0 1 0 8 0 4 4 0 1 0-8 0m8 0a4 4 0 1 0 8 0 4 4 0 1 0-8 0M5 10h8",
  schedule: "M2 3h14v13H2zM2 7h14M5 1v4m8-4v4M5 10h1m2 0h1m2 0h1m-7 3h1m2 0h1",
  assistant: "M1 4h13v9H7l-4 3v-3H1z M4 2h13v8h-1",
};

function Icon({ path }: { path: string }) {
  return (
    <svg width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="currentColor"
      strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}

type TreeProps = {
  nodes: Folder[];
  selected: string;
  navigate: (id: string) => void;
  open: (item: Item, folderId: string) => void;
};

// The rendered buttons are the current visual order, including expanded groups.
function moveFocus(event: KeyboardEvent<HTMLUListElement>) {
  const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button[data-tree]");
  if (!button) return;
  const visible = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>("[data-tree]"));
  const index = visible.indexOf(button);
  const expanded = button.getAttribute("aria-expanded");
  switch (event.key) {
    case "ArrowDown": visible[index + 1]?.focus(); break;
    case "ArrowUp": visible[index - 1]?.focus(); break;
    case "Home": visible[0]?.focus(); break;
    case "End": visible.at(-1)?.focus(); break;
    case "ArrowRight":
      if (expanded === "false") button.parentElement?.querySelector<HTMLButtonElement>(".pt-toggle")?.click();
      if (expanded === "true") visible[index + 1]?.focus();
      break;
    case "ArrowLeft":
      if (expanded === "true") button.parentElement?.querySelector<HTMLButtonElement>(".pt-toggle")?.click();
      else button.closest("ul")?.parentElement?.querySelector<HTMLButtonElement>(":scope > .pt-row [data-tree]")?.focus();
      break;
    default: return;
  }
  event.preventDefault();
}

export function WorkspaceTree({ nodes, selected, navigate, open }: TreeProps) {
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});

  function branch(folder: Folder) {
    const { id, label, items, children } = folder;
    const hasChildren = !["today", "unread"].includes(id) && Boolean(children?.length || items.length);
    const isOpen = hasChildren && (expanded[id] ?? folder.expanded ?? false);
    const count = items.filter(item => item.unread).length;
    const section = id === "texts" || (id === "mail" && !nodes.some(n => n.id === "texts"))
      ? "Sources" : id === "assistant" ? "Personal" : undefined;
    return (
      <li key={id}>
        {section && <h2>{section}</h2>}
        <div className="pt-row" data-selected={id === selected}>
          {hasChildren &&
            <button className="pt-toggle" tabIndex={-1} aria-expanded={isOpen}
              aria-label={(isOpen ? "Collapse " : "Expand ") + label}
              title={(isOpen ? "Collapse " : "Expand ") + label}
              onClick={() => setExpanded(prev => ({ ...prev, [id]: !isOpen }))}>
              <Icon path="M7 4l5 5-5 5" />
            </button>}
          <button data-tree="" className="pt-label" aria-current={id === selected ? "page" : undefined}
            aria-expanded={hasChildren ? isOpen : undefined} onClick={() => navigate(id)}>
            {icons[id] && <Icon path={icons[id]} />}
            <span>{label}</span>
            {count > 0 && <span className="pt-count" aria-label={count + " unread"}>{count}</span>}
          </button>
        </div>
        {isOpen && (
          <ul>
            {children ? children.map(branch) : items.slice(0, 5).map(item => (
              <li key={item.id}>
                <button className="pt-leaf" data-tree="" title={item.sender + " · " + item.time}
                  onClick={() => open(item, id)}>{item.sender}</button>
              </li>
            ))}
            {!children && items.length > 5 &&
              <li><button data-tree="" className="pt-leaf" onClick={() => navigate(id)}>Show all ({items.length})</button></li>}
          </ul>
        )}
      </li>
    );
  }

  return <ul className="pt-tree" onKeyDown={moveFocus}>{nodes.map(branch)}</ul>;
}
