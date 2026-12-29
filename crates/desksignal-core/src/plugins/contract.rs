use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    io::{BufRead, Read},
    sync::LazyLock,
};
pub(super) type Result<T> = std::result::Result<T, &'static str>;
pub(super) const INVALID: &str = "Invalid plugin data. Reinstall or update this package.";
pub(super) const LOST: &str = "Plugin disconnected.";
pub(super) const MAX: usize = 1024 * 1024;

// serde_json's Value accepts duplicate properties. Inspect the token stream first.
struct Unique;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(Unique)
    }
}
impl<'de> Visitor<'de> for Unique {
    type Value = Unique;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("unique keys")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> std::result::Result<Self, M::Error> {
        let mut seen = HashSet::new();
        while let Some(k) = m.next_key::<String>()? {
            if !seen.insert(k) {
                return Err(de::Error::custom("duplicate"));
            }
            m.next_value::<Unique>()?;
        }
        Ok(self)
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut s: S) -> std::result::Result<Self, S::Error> {
        while s.next_element::<Unique>()?.is_some() {}
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> std::result::Result<Self, E> {
        Ok(self)
    }
}
fn depth(v: &Value) -> usize {
    match v {
        Value::Array(a) => 1 + a.iter().map(depth).max().unwrap_or(0),
        Value::Object(o) => 1 + o.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}
pub(super) fn parse(bytes: &[u8], limit: usize) -> Result<Value> {
    serde_json::from_slice::<Unique>(bytes).map_err(|_| INVALID)?;
    let v = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if depth(&v) > limit {
        return Err(INVALID);
    }
    Ok(v)
}
pub(super) fn read(r: &mut impl BufRead) -> Result<Value> {
    let mut b = vec![];
    if r.take((MAX + 2) as u64)
        .read_until(b'\n', &mut b)
        .map_err(|_| LOST)?
        == 0
    {
        return Err(LOST);
    }
    if b.pop() != Some(b'\n') {
        return Err(INVALID);
    }
    if b.last() == Some(&b'\r') {
        b.pop();
    }
    if b.len() > MAX {
        return Err(INVALID);
    }
    let v = parse(&b, 32)?;
    check("frame", &v)?;
    Ok(v)
}
static SCHEMAS: LazyLock<HashMap<String, jsonschema::Validator>> = LazyLock::new(|| {
    let root: Value =
        serde_json::from_str(include_str!("../../../../docs/plugins/frames.schema.json")).unwrap();
    let manifest: Value = serde_json::from_str(include_str!(
        "../../../../docs/plugins/manifest.schema.json"
    ))
    .unwrap();
    let mut m = HashMap::new();
    for name in root["$defs"].as_object().unwrap().keys() {
        let schema = json!({"$schema":root["$schema"],"$defs":root["$defs"],"$ref":format!("#/$defs/{name}")});
        m.insert(name.clone(), jsonschema::validator_for(&schema).unwrap());
    }
    m.insert("frame".into(), jsonschema::validator_for(&root).unwrap());
    m.insert(
        "manifest".into(),
        jsonschema::validator_for(&manifest).unwrap(),
    );
    m
});
pub(super) fn check(schema: &str, v: &Value) -> Result<()> {
    if !SCHEMAS[schema].is_valid(v) {
        return Err(INVALID);
    }
    let keys: &[&str] = match schema {
        "manifest" => &["name", "release"],
        "incoming" => &["session", "accountId", "eventId", "conversationId", "from"],
        "messages" | "send" | "read" => &["session", "accountId", "conversationId"],
        "receipt" => &["session", "accountId", "conversationId", "messageId"],
        "state" | "status" | "list" | "conversations" => &["session", "accountId"],
        _ => &[],
    };
    for &key in keys {
        if let Some(s) = v[key].as_str() {
            if !visible(s) {
                return Err(INVALID);
            }
        }
    }
    Ok(())
}
pub(super) fn visible(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}
pub(super) fn string(v: &Value, key: &str) -> Result<String> {
    v[key].as_str().map(str::to_owned).ok_or(INVALID)
}
pub(super) fn choose(a: &[Value], b: &[Value]) -> Option<(u64, u64)> {
    a.iter()
        .flat_map(|x| {
            b.iter().filter_map(move |y| {
                let high = x["maxMinor"].as_u64()?.min(y["maxMinor"].as_u64()?);
                let low = x["minMinor"].as_u64()?.max(y["minMinor"].as_u64()?);
                (x["major"] == y["major"] && low <= high).then_some((x["major"].as_u64()?, high))
            })
        })
        .max()
}
fn supported(ranges: &Value) -> Result<bool> {
    let a = ranges.as_array().ok_or(INVALID)?;
    let mut seen = HashSet::new();
    for r in a {
        if !seen.insert(r["major"].as_u64().ok_or(INVALID)?)
            || r["minMinor"].as_u64().ok_or(INVALID)? > r["maxMinor"].as_u64().ok_or(INVALID)?
        {
            return Err(INVALID);
        }
    }
    Ok(choose(a, &[json!({"major":1,"minMinor":0,"maxMinor":0})]).is_some())
}
pub(super) fn select(m: &Value) -> Result<Value> {
    check("manifest", m)?;
    let incompatible = "Incompatible plugin. Update DeskSignal or the package.";
    if !visible(&string(m, "release")?) || !supported(&m["wire"])? {
        return Err(incompatible);
    }
    let version = json!({"major":1,"minor":0});
    let mut caps = json!({});
    let offered = m["capabilities"].as_object().ok_or(INVALID)?;
    for (key, v) in offered {
        if supported(&v["versions"])?
            && matches!(
                key.as_str(),
                "connection.ui" | "threads.read" | "threads.reply" | "inbox.receive"
            )
        {
            caps[key] = version.clone()
        }
    }
    if caps["threads.read"].is_null() {
        caps.as_object_mut().unwrap().remove("threads.reply");
        if caps["inbox.receive"].is_null() {
            return Err(incompatible);
        }
    }
    if offered
        .iter()
        .any(|(k, v)| v["required"] == true && caps[k].is_null())
    {
        return Err(incompatible);
    }
    Ok(json!({"pluginId":m["id"],"release":m["release"],"wire":version,"capabilities":caps}))
}
pub(super) fn matches_selection(a: &Value, b: &Value) -> bool {
    let same = |x: &Value, y: &Value| x["major"] == y["major"] && x["minor"] == y["minor"];
    let caps = |x: &Value| x["capabilities"].as_object().map(|m| m.len());
    a["pluginId"] == b["pluginId"]
        && a["release"] == b["release"]
        && same(&a["wire"], &b["wire"])
        && caps(a) == caps(b)
        && a["capabilities"]
            .as_object()
            .unwrap()
            .iter()
            .all(|(k, v)| same(v, &b["capabilities"][k]))
}
