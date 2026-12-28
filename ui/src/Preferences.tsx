import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useSystemTheme } from "./theme";

export type Settings = Record<string, boolean | string>;
type Field = {
  id: string;
  label: string;
  default: string | boolean;
  description?: string;
  placeholder?: string;
} & (
  | { type: "bool" | "text" }
  | { type: "choice"; options: { value: string; label: string }[] }
);

export type Schema = {
  groups: { id: string; label: string; settings: Field[] }[];
};

export function usePreferences() {
  const [base, setBase] = useState<Settings | null>(null);
  const [changes, setChanges] = useState<Settings>({});

  function replace(saved: Settings) {
    setBase(saved);
    setChanges({});
  }

  function edit(patch: Settings) {
    setChanges(previous => {
      const next = { ...previous, ...patch };
      for (const id of Object.keys(patch)) {
        if (next[id] === base?.[id]) delete next[id];
      }
      return next;
    });
  }

  async function save() {
    replace(await invoke<Settings>("save_app_settings", { changes }));
  }

  return {
    values: base && { ...base, ...changes }, edit, save, replace, setBase,
    dirty: Object.keys(changes).length > 0,
    discard: () => setChanges({}),
  };
}

export function Preferences({ schema, assistant = false, values, disabled, onChange }: {
  schema: Schema;
  assistant?: boolean;
  values: Settings;
  disabled: boolean;
  onChange: (id: string, value: string | boolean) => void;
}) {
  const system = useSystemTheme();
  return schema.groups.filter(group => (group.id === "assistant") === assistant).map(group => (
    <fieldset className="preferences" key={group.id} disabled={disabled}>
      {!assistant && <legend>{group.label}</legend>}
      {group.settings.map(field => {
        const { id, label } = field;
        const value = values[id] ?? field.default;
        return (
          <div key={id}>
            {field.type === "bool" ? (
              <label className="check">
                <input type="checkbox" checked={value === true}
                  onChange={e => onChange(id, e.target.checked)} />
                {label}
              </label>
            ) : field.type === "choice" ? (
              <fieldset className="options">
                <legend>{label}</legend>
                {field.options.map(option => (
                  <label key={option.value} className="check">
                    <input type="radio" name={id} checked={value === option.value}
                      onChange={() => onChange(id, option.value)} />
                    {option.label}
                    {id === "theme" && option.value === "system" && (system === "dark" ? " (Dark)" : " (Light)")}
                  </label>
                ))}
              </fieldset>
            ) : (
              <label>
                {label}
                <input type="text" value={String(value)} placeholder={field.placeholder}
                  onChange={e => onChange(id, e.target.value)} />
              </label>
            )}
            {field.description && <p className="muted">{field.description}</p>}
          </div>
        );
      })}
    </fieldset>
  ));
}
