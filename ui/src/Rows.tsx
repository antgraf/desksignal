import type { ReactNode } from "react";
import type { Item } from "./workspaceModel";
import "./preview-content.css";

export function Avatar({ item }: { item: Item }) {
  const label = item.sender.split("<")[0].trim() || item.sender;
  const initials = label.split(/\s+/).slice(0, 2).map(part => [...part][0]).join("").toUpperCase();
  return <span className="pc-avatar" data-tone={item.id} aria-hidden="true">{initials}</span>;
}

export function Rows<T extends Item>({ items, open, action }: {
  items: T[]; open: (item: T) => void; action: (item: T) => ReactNode;
}) {
  return (
    <ul className="pc-rows" onKeyDown={event => {
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      const row = (event.target as HTMLElement).closest("li");
      const next = event.key === "ArrowDown" ? row?.nextElementSibling : row?.previousElementSibling;
      event.preventDefault();
      next?.querySelector<HTMLButtonElement>("[data-item-id]")?.focus();
    }}>
      {items.map(item => (
        <li className="pc-row" key={item.id}>
          <button className="pc-body" data-item-id={item.id} onClick={() => open(item)}>
            <span className="pc-dot">{item.unread && <span className="pc-hidden">Unread</span>}</span>
            <Avatar item={item} />
            <span className="pc-summary">
              <span><strong>{item.sender}</strong> <span className="pc-meta">{item.provider || item.source}</span></span>
              <span>{item.preview}</span>
            </span>
            <span className="pc-meta">{item.time}</span>
          </button>
          {action(item)}
        </li>
      ))}
    </ul>
  );
}
