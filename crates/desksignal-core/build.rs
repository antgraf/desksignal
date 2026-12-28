//! Generate typed access for application code from the same definitions used by React.
use heck::ToSnakeCase;
use serde_json::Value;
use std::{collections::HashSet, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=settings.schema.json");
    let schema: Value = serde_json::from_str(include_str!("settings.schema.json")).unwrap();
    assert_eq!(schema["version"], 1);
    let mut names = HashSet::new();
    let mut groups = HashSet::new();
    let mut fields = String::new();
    let mut defaults = String::new();
    for group in schema["groups"].as_array().unwrap() {
        assert!(groups.insert(group["id"].as_str().unwrap()));
        assert!(group["label"].is_string());
        for field in group["settings"].as_array().unwrap() {
            let id = field["id"].as_str().unwrap();
            let name = id.to_snake_case();
            assert!(
                field.get("secret").is_none(),
                "Use the vault for credentials"
            );
            assert!(
                id.starts_with(|c: char| c.is_ascii_lowercase())
                    && id.chars().all(|c| c.is_ascii_alphanumeric())
            );
            assert!(names.insert(name.clone()), "Duplicate setting {id}");
            assert!(field["label"].is_string());
            let default = &field["default"];
            let (ty, init) = match field["type"].as_str().unwrap() {
                "bool" => ("bool", default.as_bool().unwrap().to_string()),
                kind @ ("choice" | "text") => {
                    let value = default.as_str().unwrap();
                    if kind == "choice" {
                        let mut options = HashSet::new();
                        for option in field["options"].as_array().unwrap() {
                            assert!(option["label"].is_string());
                            let option = option["value"].as_str().unwrap();
                            assert_eq!(option, option.trim());
                            assert!(options.insert(option.to_ascii_lowercase()));
                        }
                        assert!(
                            field["options"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|o| o["value"] == value),
                            "Invalid default for {id}"
                        );
                    }
                    ("String", format!("{value:?}.into()"))
                }
                _ => panic!("Unknown preference type for {id}"),
            };
            fields.push_str(&format!("#[serde(rename = {id:?})] pub {name}: {ty},\n"));
            defaults.push_str(&format!("{name}: {init},\n"));
        }
    }
    let code = format!(
        "
        #[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        pub struct Settings {{ {fields} }}
        impl Default for Settings {{
            fn default() -> Self {{ Self {{ {defaults} }} }}
        }}"
    );
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("preferences.rs"),
        code,
    )
    .unwrap();
}
