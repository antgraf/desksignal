use super::*;
use command_group::CommandGroup;
use std::{
    collections::HashSet,
    io::{BufReader, Write},
    time::{Duration, Instant},
};
pub(super) const REFUSED: &str =
    "Plugin refused the operation. Check the connection, recipient and existing drafts.";
type Reply = mpsc::Sender<Result<Value>>;
pub(super) enum Input {
    Request(String, &'static str, Value, Option<String>, Reply),
    Frame(Result<Value>),
    Cancel(u32),
}
pub(super) fn submit(
    l: &Live,
    h: &str,
    m: &'static str,
    args: Value,
    selection: Option<&str>,
) -> Result<mpsc::Receiver<Result<Value>>> {
    let (tx, rx) = mpsc::channel();
    l.tx.as_ref()
        .ok_or(STALE)?
        .try_send(Input::Request(
            h.into(),
            m,
            args,
            selection.map(str::to_owned),
            tx,
        ))
        .map_err(|_| BUSY)?;
    Ok(rx)
}
pub(super) fn wait(rx: mpsc::Receiver<Result<Value>>, method: &str) -> Result<Value> {
    rx.recv_timeout(timeout(method) + Duration::from_secs(2))
        .map_err(|_| LOST)?
}
fn timeout(m: &str) -> Duration {
    Duration::from_secs(
        if matches!(m, "send" | "messages.list" | "conversations.list") {
            130
        } else {
            15
        },
    )
}
// A request can sit behind a stalled pipe write. Check its original
// authority when the writer takes it, without holding a gate across I/O.
struct Outbound {
    bytes: Vec<u8>,
    id: u32,
    method: &'static str,
    handle: Option<String>,
    selection: Option<String>,
    deadline: Instant,
}
impl Outbound {
    fn permitted(&self, l: &Live) -> bool {
        if self.deadline <= Instant::now() || l.tx.is_none() {
            return false;
        }
        match self.method {
            "hello" | "status" => true,
            "sign_out" => l.view.phase == "signing_out",
            "show" | "hide" => self.handle.is_some() && l.view.control_handle == self.handle,
            _ => {
                self.handle.is_some()
                    && l.view.connection_handle == self.handle
                    && (self.method != "send"
                        || l.selected
                            .as_ref()
                            .is_some_and(|(_, _, key)| Some(key) == self.selection.as_ref()))
            }
        }
    }
}

struct Pending {
    method: &'static str,
    params: Value,
    reply: Option<Reply>,
    deadline: Instant,
    revision: u64,
}
struct Session<'a> {
    p: &'a Provider,
    pkg: &'a manifest::Package,
    writer: mpsc::SyncSender<Outbound>,
    last: u32,
    pending: HashMap<u32, Pending>,
    retired: HashSet<String>,
    revision: u64,
    active: bool,
    signing: Option<Reply>,
    ready_since: Option<Instant>,
}
impl Session<'_> {
    fn issue(
        &mut self,
        method: &'static str,
        params: Value,
        reply: Option<Reply>,
        handle: Option<String>,
        selection: Option<String>,
    ) -> Result<()> {
        if self.last >= i32::MAX as u32 {
            return Err(LOST);
        }
        self.last += 1;
        let mut bytes = json!({"id":self.last,"method":method,"params":params})
            .to_string()
            .into_bytes();
        if bytes.len() > MAX {
            return Err(INVALID);
        }
        bytes.push(b'\n');
        let deadline = Instant::now() + timeout(method);
        self.writer
            .try_send(Outbound {
                bytes,
                id: self.last,
                method,
                handle,
                selection,
                deadline,
            })
            .map_err(|_| LOST)?;
        self.pending.insert(
            self.last,
            Pending {
                method,
                params,
                reply,
                deadline,
                revision: self.revision,
            },
        );
        Ok(())
    }
    fn request(
        &mut self,
        h: String,
        m: &'static str,
        args: Value,
        selection: Option<String>,
        tx: Reply,
    ) -> Result<()> {
        let l = self.p.live.lock().unwrap();
        let allowed = match m {
            "sign_out" => l.view.phase == "signing_out",
            "show" | "hide" => l.view.control_handle.as_ref() == Some(&h),
            _ => l.view.connection_handle.as_ref() == Some(&h),
        };
        if !allowed {
            let _ = tx.send(Err(REFUSED));
            return Ok(());
        }
        if m == "send"
            && !l.selected.as_ref().is_some_and(|(id, _, key)| {
                args["conversationId"] == *id && Some(key) == selection.as_ref()
            })
        {
            let _ = tx.send(Err(REFUSED));
            return Ok(());
        }
        if self.pending.len() >= 32
            || m == "send" && self.pending.values().any(|x| x.method == "send")
        {
            if m == "sign_out" {
                return Err(INVALID);
            }
            let _ = tx.send(Err(BUSY));
            return Ok(());
        }
        self.issue(m, args, Some(tx), Some(h), selection)
    }
    fn state(&mut self, v: &Value) -> Result<()> {
        check("status", v)?;
        let mut l = self.p.live.lock().unwrap();
        let state = string(v, "state")?;
        if l.view.phase == "signing_out" && self.signing.is_none() {
            return Ok(());
        }
        if self.signing.is_some() && state != "signed_out" {
            return Err(INVALID);
        }
        self.revision += 1;
        if l.view.state == state && (state != "ready" || same_target(&l.target, v)) {
            return Ok(());
        }
        self.p.revoke(&mut l);
        self.ready_since = None;
        l.view.phase = "connected";
        l.view.issue = None;
        l.view.state = match state.as_str() {
            "ready" | "loading" | "signed_out" | "pairing" | "phone_offline" | "paused"
            | "in_use_elsewhere" | "network_error" | "layout_changed" => state,
            _ => "unavailable".into(),
        };
        if l.view.state == "ready" {
            if !self.retired.insert(string(v, "session")?) {
                return Err(INVALID);
            }
            l.target = json!({"session":v["session"],"accountId":v["accountId"]});
            l.view.phase = "ready";
            l.view.connection_handle = Some(nonce());
            self.ready_since = Some(Instant::now());
        }
        for key in self.pkg.hello["capabilities"].as_object().unwrap().keys() {
            if key == "connection.ui" {
                l.view.control_handle = Some(nonce())
            } else if l.view.phase != "ready" {
                continue;
            }
            l.view.features.push(key.clone());
        }
        self.p.changed();
        if let Some(tx) = self.signing.take() {
            let _ = tx.send(Ok(json!({})));
        }
        Ok(())
    }
    fn frame(&mut self, v: Value) -> Result<()> {
        if let Some(event) = v["event"].as_str() {
            if !self.active {
                return Err(INVALID);
            }
            match event {
                "state" => {
                    check("state", &v)?;
                    if self.signing.is_none() {
                        self.state(&v)?
                    }
                }
                "fatal" => {
                    return Err("Plugin stopped. Close other instances and restart DeskSignal.")
                }
                "warning" => {
                    check("warning", &v)?;
                    self.p.live.lock().unwrap().view.issue =
                        Some("Plugin reported a warning. Check the provider window.");
                    self.p.changed()
                }
                "message" => {
                    let l = self.p.live.lock().unwrap();
                    if !l.view.has("inbox.receive") {
                        return Ok(());
                    }
                    check("incoming", &v)?;
                    chrono::DateTime::parse_from_rfc3339(&string(&v, "receivedAt")?)
                        .map_err(|_| INVALID)?;
                    if same_target(&l.target, &v) {
                        self.p
                            .events
                            .try_send(Event::Incoming(
                                l.view.connection_handle.clone().ok_or(INVALID)?,
                                v,
                                l.view.grant.clone(),
                            ))
                            .map_err(|_| "Plugin queue full. Some messages may be missing.")?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        let id = v["id"].as_u64().ok_or(INVALID)? as u32;
        if id > self.last || v.get("method").is_some() {
            return Err(INVALID);
        }
        let Some(call) = self.pending.remove(&id) else {
            return Ok(());
        };
        if let Some(e) = v.get("error") {
            if matches!(call.method, "hello" | "status" | "sign_out") {
                return Err(INVALID);
            }
            let refused = matches!(
                e["code"].as_str(),
                Some(
                    "invalid"
                        | "not_ready"
                        | "not_found"
                        | "read_only"
                        | "draft_present"
                        | "recipient_unverified"
                        | "interrupted"
                        | "not_sent"
                )
            );
            if let Some(tx) = call.reply {
                let _ = tx.send(Err(if refused { REFUSED } else { LOST }));
            }
            return Ok(());
        }
        let mut r = v["result"].clone();
        match call.method {
            "hello" => {
                check("helloReply", &v)?;
                if !matches_selection(&self.pkg.hello, &r) {
                    return Err(INVALID);
                }
                self.active = true;
                self.issue("status", json!({}), None, None, None)?;
            }
            "status" => {
                if call.revision == self.revision {
                    self.state(&r)?
                } else {
                    self.issue("status", json!({}), None, None, None)?
                }
            }
            "sign_out" => {
                self.signing = call.reply;
                return self.issue("status", json!({}), None, None, None);
            }
            "show" | "hide" => {}
            method => {
                let (schema, field, key) = match method {
                    "send" => ("receipt", "", ""),
                    "messages.list" => ("messages", "messages", "messageId"),
                    _ => ("conversations", "conversations", "conversationId"),
                };
                check(schema, &r)?;
                if !same_target(&call.params, &r)
                    || method != "conversations.list"
                        && call.params["conversationId"] != r["conversationId"]
                {
                    return Err(INVALID);
                }
                let mut l = self.p.live.lock().unwrap();
                if !same_target(&l.target, &call.params) {
                    return Ok(());
                }
                if method != "send" {
                    let items = r[field].as_array().ok_or(INVALID)?;
                    let mut seen = HashSet::new();
                    if items.len() > 25
                        || items.iter().any(|i| {
                            i[key]
                                .as_str()
                                .is_none_or(|s| !visible(s) || !seen.insert(s))
                        })
                    {
                        return Err(INVALID);
                    }
                    if method == "conversations.list" {
                        l.threads = items
                            .iter()
                            .map(|i| {
                                (
                                    i[key].as_str().unwrap().into(),
                                    i["name"].as_str().unwrap().into(),
                                )
                            })
                            .collect();
                        if l.selected
                            .as_ref()
                            .is_some_and(|(thread, name, _)| l.threads.get(thread) != Some(name))
                        {
                            l.selected = None;
                        }
                    } else {
                        let thread = string(&r, "conversationId")?;
                        let name = l.threads.get(&thread).ok_or(INVALID)?.clone();
                        let selection = nonce();
                        l.selected = Some((thread, name, selection.clone()));
                        r = json!({"messages":items,"selection":selection});
                    }
                }
            }
        }
        if let Some(tx) = call.reply {
            let _ = tx.send(Ok(r));
        }
        Ok(())
    }
    fn run(&mut self, rx: mpsc::Receiver<Input>) -> Result<()> {
        self.issue("hello", self.pkg.hello.clone(), None, None, None)?;
        while !self.p.stop.load(Ordering::Acquire) {
            if self.pending.values().any(|x| Instant::now() >= x.deadline) {
                return Err(LOST);
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Input::Request(h, m, a, key, tx)) => self.request(h, m, a, key, tx)?,
                Ok(Input::Cancel(id)) => {
                    if let Some(call) = self.pending.remove(&id) {
                        if call.method == "sign_out" {
                            return Err(INVALID);
                        }
                        if let Some(tx) = call.reply {
                            let _ = tx.send(Err(REFUSED));
                        }
                    }
                }
                Ok(Input::Frame(frame)) => self.frame(frame?)?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(LOST),
            }
        }
        Ok(())
    }
}
fn same_target(a: &Value, b: &Value) -> bool {
    a["session"] == b["session"] && a["accountId"] == b["accountId"]
}

fn launch(p: &Arc<Provider>, pkg: &manifest::Package, budget: &mut usize) -> Result<()> {
    let mut command = pkg.command()?;
    let mut group = command.group();
    #[cfg(windows)]
    group.kill_on_drop(true);
    let mut child = group.spawn().map_err(|_| LOST)?;
    let mut stdin = child.inner().stdin.take().unwrap();
    let mut stdout = BufReader::new(child.inner().stdout.take().unwrap());
    let (tx, rx) = mpsc::sync_channel(256);
    let (writer, writes) = mpsc::sync_channel::<Outbound>(32);
    {
        let mut l = p.live.lock().unwrap();
        l.generation = nonce();
        l.tx = Some(tx.clone());
    }
    let fail = tx.clone();
    let provider = p.clone();
    let output = thread::spawn(move || {
        for frame in writes {
            if provider.stop.load(Ordering::Acquire) {
                break;
            }
            if !frame.permitted(&provider.live.lock().unwrap()) {
                if fail.send(Input::Cancel(frame.id)).is_err() {
                    break;
                }
                continue;
            }
            if stdin
                .write_all(&frame.bytes)
                .and_then(|_| stdin.flush())
                .is_err()
            {
                let _ = fail.send(Input::Frame(Err(LOST)));
                break;
            }
        }
    });
    let input = thread::spawn(move || loop {
        let v = read(&mut stdout);
        let end = v.is_err();
        if tx.send(Input::Frame(v)).is_err() || end {
            break;
        }
    });
    let mut session = Session {
        p,
        pkg,
        writer,
        last: 0,
        pending: HashMap::new(),
        retired: HashSet::new(),
        revision: 0,
        active: false,
        signing: None,
        ready_since: None,
    };
    let mut result = session.run(rx);
    if session
        .ready_since
        .is_some_and(|t| t.elapsed().as_secs() >= 60)
    {
        *budget = 0
    }
    {
        let mut l = p.live.lock().unwrap();
        if l.view.phase == "signing_out" {
            result = Err("Sign-out unconfirmed. Check the provider before restarting.")
        }
        p.revoke(&mut l);
        l.tx = None;
        l.view.phase = "stopping";
        l.view.state.clear();
        p.changed();
    }
    drop(session);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if child.inner().try_wait().ok().flatten().is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = output.join();
    let _ = input.join();
    result
}
pub(super) fn supervise(p: Arc<Provider>, pkg: manifest::Package) {
    let mut budget = 0;
    while !p.stop.load(Ordering::Acquire) {
        {
            let mut l = p.live.lock().unwrap();
            l.view.phase = "starting";
            l.view.issue = None;
            p.changed();
        }
        let Err(err) = launch(&p, &pkg, &mut budget) else {
            break;
        };
        let transient = err == LOST;
        let retry = transient && budget < 2;
        {
            let mut l = p.live.lock().unwrap();
            l.view.issue = Some(err);
            l.view.phase = if retry { "reconnecting" } else { "failed" };
            if transient && !retry {
                l.view.control_handle = Some(nonce())
            }
            p.changed();
        }
        if !transient {
            break;
        }
        if retry {
            for _ in 0..[10, 50][budget] {
                if p.stop.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            budget += 1;
        } else {
            while !p.stop.load(Ordering::Acquire) {
                if std::mem::take(&mut p.live.lock().unwrap().retry) {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            budget = 0;
        }
    }
}

#[cfg(test)]
#[test]
fn queued_write_rechecks_authority() {
    let mut live = Live::default();
    live.tx = Some(mpsc::sync_channel(1).0);
    live.view.connection_handle = Some("first".into());
    live.selected = Some(("thread".into(), "Alex".into(), "key".into()));
    let frame = Outbound {
        bytes: vec![],
        id: 5,
        method: "send",
        handle: Some("first".into()),
        selection: Some("key".into()),
        deadline: Instant::now() + timeout("send"),
    };
    assert!(frame.permitted(&live));
    live.view.connection_handle = Some("second".into());
    assert!(!frame.permitted(&live));
    live.view.connection_handle = None;
    live.view.phase = "signing_out";
    assert!(!frame.permitted(&live));
    live.tx = None;
    assert!(!frame.permitted(&live));
}
