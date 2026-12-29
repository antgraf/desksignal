import { AssistantView } from "./AssistantView";

export function AssistantApp() {
  return (
    <main>
      <header>
        <h1>DeskSignal assistant</h1>
        <p className="muted">General chat with tools for connected accounts. Actions require your confirmation.</p>
      </header>
      <AssistantView compact />
    </main>
  );
}
