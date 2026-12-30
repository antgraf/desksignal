export type Item = {
  id: string;
  sender: string;
  source: "Email" | "Text" | "Event";
  provider?: string;
  preview: string;
  time: string;
  unread: boolean;
  category?: string;
};

export type Folder = { id: string; label: string; items: Item[]; children?: Folder[]; expanded?: boolean };

export function flatten(nodes: Folder[]): Folder[] {
  return nodes.flatMap(node => [node, ...flatten(node.children ?? [])]);
}
