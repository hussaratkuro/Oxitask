//! The phone app, through the Oxisync relay. This PC is the one place where
//! boards, log and notes are written: it sends them up as `state` whenever
//! they were saved, and the phone sends back, as `edit`, the list of what was
//! done there that it hasn't seen in a state yet. Each of those has a number;
//! what's taken in here is remembered by that number, so a list that comes
//! twice changes nothing twice.
//!
//! Cards and notes made on the phone carry an id of the phone's own (below
//! zero) until they get theirs here; `ids` remembers which became which, so
//! later changes to them still find them.

use crate::model::{Check, Id, InboxEntry, Store};
use crate::sync::Pairing;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// What of the phone's doings is in the store already.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct Taken {
    /// The number of the last one taken in.
    #[serde(default)]
    pub applied: u64,
    /// The phone's own ids and what they are here.
    #[serde(default)]
    pub ids: BTreeMap<i64, Id>,
}

impl Taken {
    pub fn load(dir: &Path) -> Self {
        std::fs::read(dir.join("phone.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        crate::model::save_json(&dir.join("phone.json"), self)
    }

    fn id(&self, v: &Value) -> Option<Id> {
        let n = v.as_i64()?;
        if n < 0 { self.ids.get(&n).copied() } else { Some(n as Id) }
    }
}

/// A text changed on the phone from `was` to `now`: if it changed here too
/// since, both stay, the phone's under a line that says so.
fn retext(here: &mut String, v: &Value) {
    let (Some(was), Some(now)) = (v["was"].as_str(), v["now"].as_str()) else { return };
    if here == was || here.trim().is_empty() {
        *here = now.to_string();
    } else if here != now {
        *here = format!("{}\n\n— from the phone —\n{now}", here.trim_end());
    }
}

/// What changed: (boards, log, notes).
pub type Changed = (bool, bool, bool);

/// Takes in what the phone did and hasn't been taken in yet.
pub fn apply(store: &mut Store, taken: &mut Taken, ops: &[Value]) -> Changed {
    let mut ch = (false, false, false);
    for op in ops {
        let Some(n) = op["n"].as_u64().filter(|n| *n > taken.applied) else { continue };
        taken.applied = n;
        let text = |k: &str| op[k].as_str().map(str::trim).filter(|s| !s.is_empty());
        match op["op"].as_str().unwrap_or_default() {
            "card.add" => {
                let (Some(list), Some(title)) = (taken.id(&op["list"]), text("title")) else { continue };
                if let Some(id) = store.boards.add_card(list, title) {
                    op["tmp"].as_i64().filter(|t| *t < 0).map(|t| taken.ids.insert(t, id));
                    ch.0 = true;
                }
            }
            "card.set" => {
                let Some(c) = taken.id(&op["card"]).and_then(|id| store.boards.card_mut(id)) else { continue };
                if let Some(t) = text("title") {
                    c.title = t.to_string();
                }
                retext(&mut c.desc, &op["desc"]);
                if let Some(d) = op.get("due") {
                    c.due = d.as_str().and_then(|s| s.parse().ok());
                }
                ch.0 = true;
            }
            "card.move" => {
                if let (Some(card), Some(list)) = (taken.id(&op["card"]), taken.id(&op["list"])) {
                    ch.0 |= store.boards.move_card(card, list, None);
                }
            }
            "card.archive" => {
                let Some(c) = taken.id(&op["card"]).and_then(|id| store.boards.card_mut(id)) else { continue };
                c.archived = op["on"] != false;
                ch.0 = true;
            }
            "check.add" => {
                let (Some(c), Some(t)) = (taken.id(&op["card"]).and_then(|id| store.boards.card_mut(id)), text("text")) else { continue };
                c.checklist.push(Check { text: t.to_string(), done: false });
                ch.0 = true;
            }
            // The list has no ids: the item is the one at that place if its
            // text still fits, else the first with that text.
            what @ ("check.set" | "check.del") => {
                let (Some(c), Some(t)) = (taken.id(&op["card"]).and_then(|id| store.boards.card_mut(id)), op["text"].as_str()) else { continue };
                let at = op["at"].as_u64().map(|a| a as usize).filter(|a| c.checklist.get(*a).is_some_and(|k| k.text == t)).or_else(|| c.checklist.iter().position(|k| k.text == t));
                let Some(at) = at else { continue };
                if what == "check.del" {
                    c.checklist.remove(at);
                } else {
                    c.checklist[at].done = op["done"] == true;
                }
                ch.0 = true;
            }
            "log.add" => {
                let (Some(day), Some(t)) = (op["day"].as_str().and_then(|d| d.parse().ok()), text("text")) else { continue };
                let card = taken.id(&op["card"]).filter(|id| store.boards.card(*id).is_some());
                let title = card.and_then(|id| store.boards.card(id)).map(|c| c.title.clone()).unwrap_or_default();
                Store::merge(&mut store.log, vec![InboxEntry { day, card, title, topic: text("topic").map(String::from), text: t.to_string() }]);
                ch.1 = true;
            }
            "note.add" => {
                let id = store.notes.add(text("title").unwrap_or("Note"), chrono::Local::now().naive_local());
                if let Some(n) = store.notes.get_mut(id) {
                    n.text = op["text"].as_str().unwrap_or_default().to_string();
                }
                op["tmp"].as_i64().filter(|t| *t < 0).map(|t| taken.ids.insert(t, id));
                ch.2 = true;
            }
            "note.set" => {
                let Some(note) = taken.id(&op["note"]).and_then(|id| store.notes.get_mut(id)) else { continue };
                if let Some(t) = text("title") {
                    note.title = t.to_string();
                }
                retext(&mut note.text, &op["text"]);
                ch.2 = true;
            }
            _ => {}
        }
    }
    // Only the newest are ever asked about again.
    while taken.ids.len() > 500 {
        taken.ids.pop_last();
    }
    ch
}

/// What the phone shows: the saved files as they are, and what's been taken in.
fn state(dir: &Path) -> Option<String> {
    let raw = |name: &str, empty: &str| std::fs::read_to_string(dir.join(name)).ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| empty.to_string());
    let boards = std::fs::read_to_string(dir.join("boards.json")).ok()?;
    let taken = Taken::load(dir);
    Some(format!(
        "{{\"boards\":{boards},\"log\":{},\"notes\":{},\"settings\":{},\"applied\":{},\"ids\":{}}}",
        raw("log.json", "{\"next_id\":1,\"days\":{}}"),
        raw("notes.json", "{\"next_id\":1,\"notes\":[]}"),
        raw("settings.json", "{}"),
        taken.applied,
        json!(taken.ids)
    ))
}

#[derive(Default)]
struct Shared {
    dir: PathBuf,
    pairing: Option<Pairing>,
    /// The state as last sent.
    sent: String,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn shared<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    f(SHARED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Shared::default))
}

pub fn pairing() -> Option<Pairing> {
    shared(|s| s.pairing.clone())
}

pub fn pair() -> Result<(), String> {
    let dir = shared(|s| s.dir.clone());
    let p = Pairing::create(&dir.join("sync.json"))?;
    // A new phone starts counting from one.
    Taken::default().save(&dir).map_err(|e| e.to_string())?;
    shared(|s| (s.pairing, s.sent) = (Some(p), String::new()));
    Ok(())
}

pub fn unpair() -> Result<(), String> {
    let (dir, p) = shared(|s| (s.dir.clone(), s.pairing.take()));
    p.map_or(Ok(()), |p| p.remove(&dir.join("sync.json")))
}

pub enum Heard {
    Ops(Vec<Value>),
    Trouble(String),
}

/// Sends the saved files up when they changed and listens for the phone.
pub fn start(ctx: &eframe::egui::Context, dir: &Path) -> Receiver<Heard> {
    shared(|s| (s.dir, s.pairing) = (dir.to_path_buf(), Pairing::load(&dir.join("sync.json"))));
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let (mut said, mut n, mut edit_rev, mut space) = (String::new(), 0u32, 0u64, String::new());
        loop {
            std::thread::sleep(Duration::from_secs(3));
            n += 1;
            let (dir, pairing, sent) = shared(|s| (s.dir.clone(), s.pairing.clone(), s.sent.clone()));
            let Some(p) = pairing else { continue };
            if p.space != space {
                (space, edit_rev) = (p.space.clone(), 0);
            }
            let mut r = Ok(());
            if let Some(now) = state(&dir).filter(|now| *now != sent) {
                r = p.put("state", now.as_bytes()).map(drop);
                if r.is_ok() {
                    shared(|s| s.sent = now);
                }
            }
            let mut heard = None;
            if r.is_ok() && n % 4 == 0 {
                r = p.get("edit", edit_rev).map(|got| {
                    let Some((rev, body)) = got else { return };
                    edit_rev = rev;
                    let ops = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v["ops"].as_array().cloned()).unwrap_or_default();
                    heard = Some(Heard::Ops(ops));
                });
            }
            // Trouble is said once, until something works again.
            match r {
                Ok(()) => said.clear(),
                Err(e) if e != said => {
                    said = e.clone();
                    heard = Some(Heard::Trouble(e));
                }
                Err(_) => {}
            }
            if let Some(h) = heard {
                if tx.send(h).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::temp_dir;

    #[test]
    fn what_the_phone_did_is_taken_in_once() {
        let dir = temp_dir("phone");
        let (mut s, _) = Store::load(&dir);
        let (todo, doing) = (s.boards.boards[0].lists[0].id, s.boards.boards[0].lists[1].id);
        let old = s.boards.add_card(todo, "Old card").unwrap();
        s.boards.card_mut(old).unwrap().desc = "as on the PC".into();
        s.boards.card_mut(old).unwrap().checklist = vec![Check { text: "one".into(), done: false }, Check { text: "two".into(), done: false }];
        let note = s.notes.add("Meeting", chrono::NaiveDateTime::default());
        s.notes.get_mut(note).unwrap().text = "typed here since".into();
        let mut t = Taken::default();
        let ops = vec![
            json!({ "n": 1, "op": "card.add", "tmp": -1, "list": todo, "title": " From the phone " }),
            json!({ "n": 2, "op": "card.set", "card": -1, "desc": { "was": "", "now": "details" }, "due": "2026-12-24" }),
            json!({ "n": 3, "op": "card.move", "card": -1, "list": doing }),
            json!({ "n": 4, "op": "check.add", "card": -1, "text": "pack" }),
            json!({ "n": 5, "op": "check.set", "card": old, "at": 0, "text": "two", "done": true }),
            json!({ "n": 6, "op": "card.set", "card": old, "title": "Old card, renamed", "desc": { "was": "before", "now": "from the phone" } }),
            json!({ "n": 7, "op": "log.add", "day": "2026-12-09", "card": -1, "text": "started" }),
            json!({ "n": 8, "op": "log.add", "day": "2026-12-09", "text": "a loose line" }),
            json!({ "n": 9, "op": "note.add", "tmp": -9, "title": "Shopping", "text": "milk" }),
            json!({ "n": 10, "op": "note.set", "note": -9, "text": { "was": "milk", "now": "milk, bread" } }),
            json!({ "n": 11, "op": "note.set", "note": note, "text": { "was": "", "now": "typed on the phone" } }),
            json!({ "n": 12, "op": "card.archive", "card": 99999 }),
            json!({ "n": 13, "op": "nonsense" }),
        ];
        assert_eq!(apply(&mut s, &mut t, &ops), (true, true, true));
        let new = t.ids[&-1];
        let c = s.boards.card(new).unwrap();
        assert_eq!((c.title.as_str(), c.desc.as_str(), c.due.map(|d| d.to_string()).as_deref(), c.checklist.len()), ("From the phone", "details", Some("2026-12-24"), 1));
        assert_eq!(s.boards.list_of(new).unwrap().id, doing);
        let o = s.boards.card(old).unwrap();
        assert_eq!((o.title.as_str(), o.checklist[1].done, o.checklist[0].done), ("Old card, renamed", true, false));
        assert_eq!(o.desc, "as on the PC\n\n— from the phone —\nfrom the phone", "changed on both sides: both stay");
        let day = s.log.day("2026-12-09".parse().unwrap());
        assert_eq!((day.len(), day[0].card, day[0].title.as_str(), day[1].lines[0].text.as_str()), (2, Some(new), "From the phone", "a loose line"));
        assert_eq!(s.notes.get(t.ids[&-9]).unwrap().text, "milk, bread");
        assert_eq!(s.notes.get(note).unwrap().text, "typed here since\n\n— from the phone —\ntyped on the phone");
        assert_eq!(t.applied, 13);
        // The same list again, with one more.
        let before = (s.boards.clone(), s.log.clone(), s.notes.clone());
        let mut again = ops.clone();
        again.push(json!({ "n": 14, "op": "card.archive", "card": -1 }));
        assert_eq!(apply(&mut s, &mut t, &again), (true, false, false));
        assert!(s.boards.card(new).unwrap().archived);
        assert_eq!((&s.log, &s.notes, s.boards.boards[0].lists[0].cards.len()), (&before.1, &before.2, before.0.boards[0].lists[0].cards.len()));
        // What goes to the phone says so.
        s.save_boards().unwrap();
        t.save(&dir).unwrap();
        let v: Value = serde_json::from_str(&state(&dir).unwrap()).unwrap();
        assert_eq!((v["applied"].as_u64(), v["ids"]["-1"].as_u64(), v["boards"]["boards"][0]["name"].as_str(), v["log"]["days"].is_object()), (Some(14), Some(new), Some("My board"), true));
        std::fs::remove_dir_all(&dir).ok();
    }
}
