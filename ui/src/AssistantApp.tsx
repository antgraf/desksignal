import { AssistantView } from "./AssistantView";

export function AssistantApp() {
  return (
    <main>
      <header>
        <h1>DeskSignal assistant</h1>
        <p className="muted">
          General chat with tools for mail, SMS, and calendar. A text is sent only after you confirm.
        </p>
      </header>
      <AssistantView compact />
    </main>
  );
}
