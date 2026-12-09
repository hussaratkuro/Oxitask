//! Boards, cards and the day log, kept as plain JSON files in one folder and
//! written atomically (temp file, fsync, rename) on every change. The command
//! line appends quick log lines to `inbox.jsonl`; the window takes them in.

use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub type Id = u64;

/// Deepest outline level under a card (0-based), so 8 levels in all.
pub const MAX_DEPTH: u8 = 7;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Label {
    pub id: Id,
    pub name: String,
    /// Index into the label colours (see `board::LABEL_COLORS`).
    pub color: u8,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
pub struct Check {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Card {
    pub id: Id,
    pub title: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub labels: Vec<Id>,
    #[serde(default)]
    pub due: Option<NaiveDate>,
    #[serde(default)]
    pub checklist: Vec<Check>,
    #[serde(default)]
    pub archived: bool,
}

impl Card {
    pub fn progress(&self) -> (usize, usize) {
        (self.checklist.iter().filter(|c| c.done).count(), self.checklist.len())
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct List {
    pub id: Id,
    pub name: String,
    /// Cards here count as finished (not shown as unfinished in Today).
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub cards: Vec<Card>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Board {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub labels: Vec<Label>,
    #[serde(default)]
    pub lists: Vec<List>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Boards {
    pub next_id: Id,
    pub boards: Vec<Board>,
}

impl Default for Boards {
    fn default() -> Self {
        let mut b = Boards { next_id: 1, boards: Vec::new() };
        b.add_board("My board");
        b
    }
}

impl Boards {
    pub fn new_id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id - 1
    }

    /// A new board with the usual lists and a few labels.
    pub fn add_board(&mut self, name: &str) -> Id {
        let id = self.new_id();
        let mut lists = Vec::new();
        for n in ["To do", "Doing", "Review", "Done"] {
            lists.push(List { id: self.new_id(), name: n.into(), done: n == "Done", cards: Vec::new() });
        }
        let labels = [("Bug", 3), ("Feature", 0), ("Urgent", 4), ("Waiting", 1)]
            .into_iter()
            .map(|(n, c)| Label { id: self.new_id(), name: n.into(), color: c })
            .collect();
        self.boards.push(Board { id, name: name.into(), labels, lists });
        id
    }

    pub fn board(&self, id: Id) -> Option<&Board> {
        self.boards.iter().find(|b| b.id == id)
    }

    pub fn board_mut(&mut self, id: Id) -> Option<&mut Board> {
        self.boards.iter_mut().find(|b| b.id == id)
    }

    /// (board, list, card) indexes of a card.
    pub fn locate(&self, card: Id) -> Option<(usize, usize, usize)> {
        for (bi, b) in self.boards.iter().enumerate() {
            for (li, l) in b.lists.iter().enumerate() {
                if let Some(ci) = l.cards.iter().position(|c| c.id == card) {
                    return Some((bi, li, ci));
                }
            }
        }
        None
    }

    pub fn card(&self, id: Id) -> Option<&Card> {
        self.locate(id).map(|(b, l, c)| &self.boards[b].lists[l].cards[c])
    }

    pub fn card_mut(&mut self, id: Id) -> Option<&mut Card> {
        self.locate(id).map(|(b, l, c)| &mut self.boards[b].lists[l].cards[c])
    }

    pub fn list_of(&self, card: Id) -> Option<&List> {
        self.locate(card).map(|(b, l, _)| &self.boards[b].lists[l])
    }

    pub fn locate_list(&self, list: Id) -> Option<(usize, usize)> {
        self.boards.iter().enumerate().find_map(|(bi, b)| b.lists.iter().position(|l| l.id == list).map(|li| (bi, li)))
    }

    pub fn add_card(&mut self, list: Id, title: &str) -> Option<Id> {
        let id = self.new_id();
        let (b, l) = self.locate_list(list)?;
        self.boards[b].lists[l].cards.push(Card {
            id,
            title: title.trim().to_string(),
            desc: String::new(),
            labels: Vec::new(),
            due: None,
            checklist: Vec::new(),
            archived: false,
        });
        Some(id)
    }

    /// Moves a card into `list`, just before the card `before` (None: at the end).
    /// Cards can go to a list on another board too.
    pub fn move_card(&mut self, card: Id, list: Id, before: Option<Id>) -> bool {
        if before == Some(card) {
            return false;
        }
        let Some((b, l, c)) = self.locate(card) else { return false };
        if self.locate_list(list).is_none() {
            return false;
        }
        let moved = self.boards[b].lists[l].cards.remove(c);
        let (tb, tl) = self.locate_list(list).unwrap();
        let cards = &mut self.boards[tb].lists[tl].cards;
        let at = before.and_then(|x| cards.iter().position(|c| c.id == x)).unwrap_or(cards.len());
        cards.insert(at, moved);
        true
    }

    /// Moves a list just before the list `before` on the same board (None: last).
    pub fn move_list(&mut self, list: Id, before: Option<Id>) -> bool {
        if before == Some(list) {
            return false;
        }
        let Some((b, l)) = self.locate_list(list) else { return false };
        let lists = &mut self.boards[b].lists;
        let moved = lists.remove(l);
        let at = before.and_then(|x| lists.iter().position(|l| l.id == x)).unwrap_or(lists.len());
        lists.insert(at, moved);
        true
    }

    /// Cards whose title matches `name`: the exact titles (ignoring case and
    /// accents) if any, otherwise those containing it. Open cards come first.
    pub fn find_cards(&self, name: &str) -> Vec<(Id, String)> {
        let q = fold(name.trim());
        let all: Vec<&Card> = self.boards.iter().flat_map(|b| &b.lists).flat_map(|l| &l.cards).collect();
        let mut hits: Vec<&&Card> = all.iter().filter(|c| fold(c.title.trim()) == q).collect();
        if hits.is_empty() {
            hits = all.iter().filter(|c| fold(&c.title).contains(&q)).collect();
        }
        if hits.iter().any(|c| !c.archived) {
            hits.retain(|c| !c.archived);
        }
        hits.into_iter().map(|c| (c.id, c.title.clone())).collect()
    }
}

// ---------------------------------------------------------------- day log

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Line {
    pub id: Id,
    pub depth: u8,
    pub text: String,
}

/// What was done on one card (or loose lines on no card) on one day.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Block {
    #[serde(default)]
    pub card: Option<Id>,
    /// The card's title when logged, used if the card is deleted later.
    #[serde(default)]
    pub title: String,
    pub lines: Vec<Line>,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Log {
    pub next_id: Id,
    pub days: BTreeMap<NaiveDate, Vec<Block>>,
}

impl Default for Log {
    fn default() -> Self {
        Log { next_id: 1, days: BTreeMap::new() }
    }
}

impl Log {
    pub fn new_id(&mut self) -> Id {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn day(&self, day: NaiveDate) -> &[Block] {
        self.days.get(&day).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The card's block on that day, made at the end if it isn't there yet:
    /// cards keep the order of their first entry of the day.
    pub fn card_block(&mut self, day: NaiveDate, card: Id, title: &str) -> usize {
        let blocks = self.days.entry(day).or_default();
        if let Some(i) = blocks.iter().position(|b| b.card == Some(card)) {
            return i;
        }
        blocks.push(Block { card: Some(card), title: title.to_string(), lines: Vec::new() });
        blocks.len() - 1
    }

    /// Adds a top-level line under a card, or a loose one: loose lines join
    /// the last block when it is loose, so they stay in the order written.
    pub fn add_line(&mut self, day: NaiveDate, card: Option<(Id, &str)>, text: &str) -> (usize, Id) {
        let id = self.new_id();
        let line = Line { id, depth: 0, text: text.trim().to_string() };
        let bi = match card {
            Some((c, t)) => self.card_block(day, c, t),
            None => {
                let blocks = self.days.entry(day).or_default();
                if blocks.last().is_none_or(|b| b.card.is_some()) {
                    blocks.push(Block { card: None, title: String::new(), lines: Vec::new() });
                }
                blocks.len() - 1
            }
        };
        self.days.get_mut(&day).unwrap()[bi].lines.push(line);
        (bi, id)
    }

    /// Drag and drop between blocks of a day: the line with what is under it
    /// leaves block `from` and lands before line `to` of block `into` at `depth`.
    pub fn move_between(&mut self, day: NaiveDate, from: usize, line: Id, into: usize, to: usize, depth: u8) -> bool {
        let Some(blocks) = self.days.get_mut(&day) else { return false };
        if from == into || from >= blocks.len() || into >= blocks.len() {
            return false;
        }
        let Some(i) = blocks[from].lines.iter().position(|l| l.id == line) else { return false };
        let e = subtree_end(&blocks[from].lines, i);
        let mut part: Vec<Line> = blocks[from].lines.drain(i..e).collect();
        normalize(&mut blocks[from].lines);
        let dst = &mut blocks[into].lines;
        let at = to.min(dst.len());
        let max = if at == 0 { 0 } else { dst[at - 1].depth + 1 };
        let shift = depth.min(max).min(MAX_DEPTH) as i16 - part[0].depth as i16;
        for l in &mut part {
            l.depth = (l.depth as i16 + shift).clamp(0, MAX_DEPTH as i16) as u8;
        }
        dst.splice(at..at, part);
        normalize(dst);
        true
    }

    /// Drops blocks without lines and days without blocks.
    pub fn tidy(&mut self) {
        for blocks in self.days.values_mut() {
            blocks.retain(|b| !b.lines.is_empty());
        }
        self.days.retain(|_, b| !b.is_empty());
    }

    /// Adds a line under the topic (a top line of the day's message) that
    /// matches `topic` (ignoring case and accents; else the one containing it);
    /// a topic nobody wrote yet is started at the end.
    pub fn add_under(&mut self, day: NaiveDate, topic: &str, text: &str) -> Id {
        let q = fold(topic.trim());
        let tops: Vec<(usize, usize, String)> = self
            .day(day)
            .iter()
            .enumerate()
            .filter(|(_, b)| b.card.is_none())
            .flat_map(|(bi, b)| b.lines.iter().enumerate().filter(|(_, l)| l.depth == 0).map(move |(li, l)| (bi, li, fold(l.text.trim()))))
            .collect();
        let exact = tops.iter().find(|t| t.2 == q);
        let partial: Vec<_> = tops.iter().filter(|t| t.2.contains(&q)).collect();
        let found = exact.or(if partial.len() == 1 { partial.first().copied() } else { None }).map(|t| (t.0, t.1));
        let (bi, li) = found.unwrap_or_else(|| {
            let (bi, _) = self.add_line(day, None, topic);
            (bi, self.days[&day][bi].lines.len() - 1)
        });
        let id = self.new_id();
        let lines = &mut self.days.get_mut(&day).unwrap()[bi].lines;
        let at = subtree_end(lines, li);
        lines.insert(at, Line { id, depth: 1, text: text.trim().to_string() });
        id
    }
}

/// End (exclusive) of the line at `i` together with the lines nested under it.
pub fn subtree_end(lines: &[Line], i: usize) -> usize {
    let d = lines[i].depth;
    let mut e = i + 1;
    while e < lines.len() && lines[e].depth > d {
        e += 1;
    }
    e
}

/// Every line at most one level deeper than the one above it; the first at 0.
pub fn normalize(lines: &mut [Line]) {
    let mut prev: Option<u8> = None;
    for l in lines.iter_mut() {
        l.depth = match prev {
            None => 0,
            Some(p) => l.depth.min(p + 1).min(MAX_DEPTH),
        };
        prev = Some(l.depth);
    }
}

/// Tab: the line (with what is under it) goes one level deeper.
pub fn indent(lines: &mut [Line], i: usize) -> bool {
    if i == 0 || lines[i].depth > lines[i - 1].depth || lines[i].depth >= MAX_DEPTH {
        return false;
    }
    let e = subtree_end(lines, i);
    for l in &mut lines[i..e] {
        l.depth = (l.depth + 1).min(MAX_DEPTH);
    }
    true
}

/// Shift+Tab: the line (with what is under it) comes one level up.
pub fn outdent(lines: &mut [Line], i: usize) -> bool {
    if lines[i].depth == 0 {
        return false;
    }
    let e = subtree_end(lines, i);
    for l in &mut lines[i..e] {
        l.depth -= 1;
    }
    true
}

/// Alt+Up: swaps the line (and what is under it) with the sibling above.
pub fn move_up(lines: &mut [Line], i: usize) -> bool {
    let d = lines[i].depth;
    let mut k = i;
    while k > 0 {
        k -= 1;
        if lines[k].depth < d {
            return false;
        }
        if lines[k].depth == d {
            let e = subtree_end(lines, i);
            lines[k..e].rotate_left(i - k);
            return true;
        }
    }
    false
}

/// Alt+Down: swaps the line (and what is under it) with the sibling below.
pub fn move_down(lines: &mut [Line], i: usize) -> bool {
    let d = lines[i].depth;
    let e = subtree_end(lines, i);
    if e >= lines.len() || lines[e].depth != d {
        return false;
    }
    let e2 = subtree_end(lines, e);
    lines[i..e2].rotate_left(e - i);
    true
}

/// Drag and drop: moves the line at `i` with what is under it so it lands
/// before the line now at `to` (`lines.len()` for the end) at `depth`.
pub fn move_to(lines: &mut Vec<Line>, i: usize, to: usize, depth: u8) {
    let e = subtree_end(lines, i);
    if (i..=e).contains(&to) && depth == lines[i].depth {
        return;
    }
    if to > i && to < e {
        return;
    }
    let mut part: Vec<Line> = lines.drain(i..e).collect();
    let at = if to > i { to - (e - i) } else { to };
    let max = if at == 0 { 0 } else { lines[at - 1].depth + 1 };
    let depth = depth.min(max).min(MAX_DEPTH);
    let shift = depth as i16 - part[0].depth as i16;
    for l in &mut part {
        l.depth = (l.depth as i16 + shift).clamp(0, MAX_DEPTH as i16) as u8;
    }
    lines.splice(at..at, part);
    normalize(lines);
}

// ---------------------------------------------------------------- settings

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Settings {
    /// Goes into branch names: 2026-11-25_<user>_card-title.
    pub user: String,
    /// Work before this hour still counts for the day before.
    #[serde(default = "default_start")]
    pub day_start_hour: u32,
    #[serde(default)]
    pub snippets: Vec<String>,
    #[serde(default)]
    pub board: Option<Id>,
}

fn default_start() -> u32 {
    4
}

impl Default for Settings {
    fn default() -> Self {
        let user = std::env::var("USER").ok().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "me".into());
        Settings {
            user,
            day_start_hour: default_start(),
            snippets: ["Commit", "Code review", "Kiadás", "Megbeszélés"].map(String::from).to_vec(),
            board: None,
        }
    }
}

/// The day a moment belongs to: before `start_hour` it is still yesterday.
pub fn log_day(t: NaiveDateTime, start_hour: u32) -> NaiveDate {
    (t - Duration::hours(start_hour.min(23) as i64)).date()
}

pub fn today(s: &Settings) -> NaiveDate {
    log_day(chrono::Local::now().naive_local(), s.day_start_hour)
}

// ---------------------------------------------------------------- text

fn base(c: char) -> Option<&'static str> {
    Some(match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' => "d",
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'í' | 'ì' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ł' | 'ľ' | 'ĺ' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ő' | 'ø' | 'ō' => "o",
        'ŕ' | 'ř' => "r",
        'ś' | 'š' | 'ş' | 'ș' => "s",
        'ß' => "ss",
        'ť' | 'ţ' | 'ț' => "t",
        'ú' | 'ù' | 'û' | 'ü' | 'ű' | 'ů' | 'ū' | 'ų' => "u",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'æ' => "ae",
        'œ' => "oe",
        _ => return None,
    })
}

/// Lower case without accents, for searching: "Árvíztűrő" → "arvizturo".
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match base(c) {
            Some(b) => out.push_str(b),
            None => out.push(c),
        }
    }
    out
}

/// Sort key in Hungarian order: a = á, o = ó < ö = ő, u = ú < ü = ű, and
/// accents only break ties. Digraphs (cs, sz, zs...) sort letter by
/// letter; add them if a real list sorts wrong.
pub fn collate_key(s: &str) -> (Vec<u32>, Vec<u8>, String) {
    let mut primary = Vec::new();
    let mut accents = Vec::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        let umlaut = matches!(c, 'ö' | 'ő' | 'ü' | 'ű');
        let accented = base(c).is_some();
        let b = base(c).map(|b| b.chars().collect::<Vec<_>>()).unwrap_or_else(|| vec![c]);
        for ch in b {
            primary.push(ch as u32 * 2 + umlaut as u32);
            accents.push(accented as u8);
        }
    }
    (primary, accents, s.to_string())
}

/// "Sötét téma" → "sotet-tema".
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in fold(s).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

pub fn branch_name(day: NaiveDate, user: &str, title: &str) -> String {
    let user = slug(user);
    format!("{}_{}_{}", day.format("%Y-%m-%d"), if user.is_empty() { "me".into() } else { user }, slug(title))
}

// ---------------------------------------------------------------- files

pub fn default_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("OXITASK_DATA").filter(|v| !v.is_empty()) {
        return d.into();
    }
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::home().join(".local/share"))
        .join("oxitask")
}

/// Writes a file so a crash at any point leaves either the old or the new
/// version: into a temp file first, flushed to disk, then renamed over.
pub fn write_atomic_with(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = path.with_extension("json.tmp");
    let mut f = File::create(&tmp)?;
    fill(&mut f)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    if let Ok(d) = File::open(dir) {
        d.sync_all().ok();
    }
    Ok(())
}

pub fn save_json<T: Serialize>(path: &Path, v: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(v).map_err(io::Error::other)?;
    write_atomic_with(path, |f| f.write_all(&bytes))
}

/// Reads a JSON file; a missing one gives the default. A file that can't be
/// read is set aside as `<name>.broken` so it is never overwritten.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path, warnings: &mut Vec<String>) -> T {
    match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => T::default(),
        Err(e) => {
            warnings.push(format!("Couldn't read {}: {e}", path.display()));
            T::default()
        }
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                let aside = path.with_extension("json.broken");
                std::fs::rename(path, &aside).ok();
                warnings.push(format!("{} was damaged ({e}); it was kept as {}", path.display(), aside.display()));
                T::default()
            }
        },
    }
}

/// One quick log line written from the command line.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct InboxEntry {
    pub day: NaiveDate,
    #[serde(default)]
    pub card: Option<Id>,
    #[serde(default)]
    pub title: String,
    /// Goes under this topic of the day's message.
    #[serde(default)]
    pub topic: Option<String>,
    pub text: String,
}

fn inbox_lock(dir: &Path) -> io::Result<File> {
    std::fs::create_dir_all(dir)?;
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("inbox.lock"))?;
    f.lock()?;
    Ok(f)
}

pub fn inbox_append(dir: &Path, e: &InboxEntry) -> io::Result<()> {
    let _lock = inbox_lock(dir)?;
    let mut f = OpenOptions::new().create(true).append(true).open(dir.join("inbox.jsonl"))?;
    let mut line = serde_json::to_string(e).map_err(io::Error::other)?;
    line.push('\n');
    f.write_all(line.as_bytes())?;
    f.sync_all()
}

/// Hands the waiting inbox lines to `take`, which must store them; only when
/// it succeeds is the inbox emptied.
pub fn inbox_drain(dir: &Path, take: impl FnOnce(Vec<InboxEntry>) -> io::Result<()>) -> io::Result<usize> {
    let path = dir.join("inbox.jsonl");
    if !path.exists() {
        return Ok(0);
    }
    let _lock = inbox_lock(dir)?;
    let mut text = String::new();
    File::open(&path)?.read_to_string(&mut text)?;
    let entries: Vec<InboxEntry> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let n = entries.len();
    if n > 0 {
        take(entries)?;
    }
    File::create(&path)?.sync_all()?;
    Ok(n)
}

pub fn inbox_peek(dir: &Path) -> Vec<InboxEntry> {
    std::fs::read_to_string(dir.join("inbox.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

// ---------------------------------------------------------------- notes

/// One pen stroke: a colour from the note palette, a width, and points
/// `[x, y, pressure]` in pixels from the drawing area's top left.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Ink {
    pub color: u8,
    pub width: f32,
    pub points: Vec<[f32; 3]>,
}

fn sketch_height() -> f32 {
    360.0
}

/// A free-form note (meeting notes): typed text plus handwriting.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Note {
    pub id: Id,
    pub title: String,
    pub created: NaiveDateTime,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub ink: Vec<Ink>,
    #[serde(default = "sketch_height")]
    pub height: f32,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Notes {
    pub next_id: Id,
    /// Newest first.
    pub notes: Vec<Note>,
}

impl Default for Notes {
    fn default() -> Self {
        Notes { next_id: 1, notes: Vec::new() }
    }
}

impl Notes {
    pub fn add(&mut self, title: &str, created: NaiveDateTime) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        self.notes.insert(0, Note { id, title: title.into(), created, text: String::new(), ink: Vec::new(), height: sketch_height() });
        id
    }

    pub fn get(&self, id: Id) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    /// Notes whose title or text holds every word of the search, accents ignored.
    pub fn find(&self, query: &str) -> Vec<&Note> {
        let q = fold(query);
        self.notes.iter().filter(|n| q.split_whitespace().all(|w| fold(&n.title).contains(w) || fold(&n.text).contains(w))).collect()
    }
}

/// Everything Oxitask keeps, and where.
pub struct Store {
    pub dir: PathBuf,
    pub boards: Boards,
    pub log: Log,
    pub notes: Notes,
    pub settings: Settings,
}

impl Store {
    pub fn load(dir: &Path) -> (Store, Vec<String>) {
        let mut w = Vec::new();
        let s = Store {
            dir: dir.to_path_buf(),
            boards: load_json(&dir.join("boards.json"), &mut w),
            log: load_json(&dir.join("log.json"), &mut w),
            notes: load_json(&dir.join("notes.json"), &mut w),
            settings: load_json(&dir.join("settings.json"), &mut w),
        };
        (s, w)
    }

    pub fn save_boards(&self) -> io::Result<()> {
        save_json(&self.dir.join("boards.json"), &self.boards)
    }

    pub fn save_log(&self) -> io::Result<()> {
        save_json(&self.dir.join("log.json"), &self.log)
    }

    pub fn save_notes(&self) -> io::Result<()> {
        save_json(&self.dir.join("notes.json"), &self.notes)
    }

    pub fn save_settings(&self) -> io::Result<()> {
        save_json(&self.dir.join("settings.json"), &self.settings)
    }

    pub fn merge(log: &mut Log, entries: Vec<InboxEntry>) {
        for e in entries {
            match &e.topic {
                Some(t) => {
                    log.add_under(e.day, t, &e.text);
                }
                None => {
                    log.add_line(e.day, e.card.map(|c| (c, e.title.as_str())), &e.text);
                }
            }
        }
    }

    /// Takes in what the command line logged; true when anything came.
    pub fn take_inbox(&mut self) -> io::Result<bool> {
        let dir = self.dir.clone();
        let mut log = self.log.clone();
        let n = inbox_drain(&dir, |entries| {
            Store::merge(&mut log, entries);
            save_json(&dir.join("log.json"), &log)
        })?;
        if n > 0 {
            self.log = log;
        }
        Ok(n > 0)
    }

    /// The title a block shows: the card's current one if it still exists.
    pub fn block_title(&self, b: &Block) -> String {
        b.card.and_then(|c| self.boards.card(c)).map(|c| c.title.clone()).unwrap_or_else(|| b.title.clone())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oxitask-test-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn notes_keep_text_and_ink_after_restart() {
        let dir = temp_dir("notes");
        let mut s = Store::load(&dir).0;
        let t = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap().and_hms_opt(14, 30, 0).unwrap();
        let a = s.notes.add("Heti egyeztetés", t);
        let b = s.notes.add("Ügyfél hívás", t);
        let n = s.notes.get_mut(a).unwrap();
        n.text = "Árvíztűrő tükörfúrógép\n- döntés: péntek".into();
        n.ink.push(Ink { color: 2, width: 3.0, points: vec![[1.0, 2.0, 0.5], [10.0, 20.0, 1.0]] });
        s.save_notes().unwrap();
        let back = Store::load(&dir).0;
        assert_eq!(back.notes, s.notes);
        assert_eq!(back.notes.notes[0].id, b, "newest first");
        assert_eq!(back.notes.find("arvizturo").iter().map(|n| n.id).collect::<Vec<_>>(), vec![a]);
        assert_eq!(back.notes.find("UGYFEL").len(), 1);
        // A notes file from before drawings existed still loads.
        std::fs::write(dir.join("notes.json"), r#"{"next_id":2,"notes":[{"id":1,"title":"x","created":"2026-12-07T10:00:00"}]}"#).unwrap();
        let (old, w) = Store::load(&dir);
        assert!(w.is_empty() && old.notes.notes[0].ink.is_empty());
    }

    fn lines(spec: &[(u8, &str)]) -> Vec<Line> {
        spec.iter().enumerate().map(|(i, (d, t))| Line { id: i as Id, depth: *d, text: t.to_string() }).collect()
    }

    fn shape(l: &[Line]) -> Vec<(u8, String)> {
        l.iter().map(|l| (l.depth, l.text.clone())).collect()
    }

    #[test]
    fn slug_with_hungarian_accents() {
        assert_eq!(slug("Sötét téma"), "sotet-tema");
        assert_eq!(slug("ÁRVÍZTŰRŐ tükörfúrógép!"), "arvizturo-tukorfurogep");
        assert_eq!(slug("  Ő és ű -- /x/ "), "o-es-u-x");
        assert_eq!(branch_name(NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(), "sam", "Sötét téma"), "2026-11-25_sam_sotet-tema");
    }

    #[test]
    fn fold_and_hungarian_sort() {
        assert_eq!(fold("Árvíztűrő Tükörfúrógép"), "arvizturo tukorfurogep");
        let mut v = ["zebra", "üveg", "Öröm", "orr", "óra", "alma", "ábra", "út", "ugrál"];
        v.sort_by_key(|s| collate_key(s));
        assert_eq!(v, ["ábra", "alma", "óra", "orr", "Öröm", "ugrál", "út", "üveg", "zebra"]);
    }

    #[test]
    fn day_boundaries_around_midnight() {
        let at = |d: u32, h: u32, m: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        // Midnight as the boundary.
        assert_eq!(log_day(at(25, 23, 59), 0), day(25));
        assert_eq!(log_day(at(26, 0, 0), 0), day(26));
        // With the day starting at 4:00, late work still counts for the evening before.
        assert_eq!(log_day(at(25, 23, 59), 4), day(25));
        assert_eq!(log_day(at(26, 0, 30), 4), day(25));
        assert_eq!(log_day(at(26, 3, 59), 4), day(25));
        assert_eq!(log_day(at(26, 4, 0), 4), day(26));
        // Month and year ends.
        assert_eq!(log_day(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap().and_hms_opt(1, 0, 0).unwrap(), 4), NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
    }

    #[test]
    fn outline_editing() {
        let mut l = lines(&[(0, "a"), (0, "b"), (1, "b1"), (0, "c")]);
        assert!(!indent(&mut l, 0));
        assert!(indent(&mut l, 1));
        assert_eq!(shape(&l), shape(&lines(&[(0, "a"), (1, "b"), (2, "b1"), (0, "c")])));
        assert!(outdent(&mut l, 1));
        assert!(move_up(&mut l, 1));
        assert_eq!(shape(&l), shape(&lines(&[(0, "b"), (1, "b1"), (0, "a"), (0, "c")])));
        assert!(move_down(&mut l, 0));
        assert_eq!(shape(&l), shape(&lines(&[(0, "a"), (0, "b"), (1, "b1"), (0, "c")])));
        assert!(!move_up(&mut l, 2), "the first child stays inside its parent");
        // Five levels and more.
        let mut deep = lines(&[(0, "1"), (0, "2"), (0, "3"), (0, "4"), (0, "5"), (0, "6")]);
        for i in 1..6 {
            for _ in 0..i {
                indent(&mut deep, i);
            }
        }
        assert_eq!(deep.iter().map(|l| l.depth).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
        // Dragging "a" under "b1", one level deeper.
        let mut l = lines(&[(0, "a"), (0, "b"), (1, "b1"), (0, "c")]);
        move_to(&mut l, 0, 3, 2);
        assert_eq!(shape(&l), shape(&lines(&[(0, "b"), (1, "b1"), (2, "a"), (0, "c")])));
        move_to(&mut l, 0, 4, 0);
        assert_eq!(shape(&l), shape(&lines(&[(0, "c"), (0, "b"), (1, "b1"), (2, "a")])));
    }

    #[test]
    fn loose_lines_keep_their_place() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let mut log = Log::default();
        log.add_line(d, Some((7, "Card")), "x");
        log.add_line(d, None, "meeting");
        log.add_line(d, None, "help");
        log.add_line(d, Some((7, "Card")), "y");
        log.add_line(d, Some((8, "Other")), "z");
        let b = log.day(d);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].lines.len(), b[1].lines.len(), b[2].card), (2, 2, Some(8)));
    }

    #[test]
    fn topics_from_the_command_line() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 26).unwrap();
        let mut log = Log::default();
        log.add_line(d, None, "Ikon méret állítás");
        log.add_line(d, None, "Bezárás mentés nélkül");
        log.add_under(d, "ikonok merete", "nincs ilyen");
        log.add_under(d, "ikon meret allitas", "Commit");
        log.add_under(d, "BEZÁRÁS", "Javítva");
        let got: Vec<(u8, &str)> = log.day(d)[0].lines.iter().map(|l| (l.depth, l.text.as_str())).collect();
        assert_eq!(got, [(0, "Ikon méret állítás"), (1, "Commit"), (0, "Bezárás mentés nélkül"), (1, "Javítva"), (0, "ikonok merete"), (1, "nincs ilyen")]);
    }

    #[test]
    fn lines_move_between_cards() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let mut log = Log::default();
        log.add_line(d, Some((1, "A")), "a1");
        log.add_line(d, Some((1, "A")), "a2");
        log.add_line(d, Some((2, "B")), "b1");
        let a2 = log.day(d)[0].lines[1].id;
        log.days.get_mut(&d).unwrap()[0].lines.push(Line { id: 99, depth: 1, text: "a2 child".into() });
        // a2 and its child go under b1.
        assert!(log.move_between(d, 0, a2, 1, 1, 1));
        let b = log.day(d);
        assert_eq!(shape(&b[0].lines), shape(&lines(&[(0, "a1")])));
        assert_eq!(shape(&b[1].lines), shape(&lines(&[(0, "b1"), (1, "a2"), (2, "a2 child")])));
        // Moving the last line out leaves an empty block that tidy removes.
        let a1 = b[0].lines[0].id;
        assert!(log.move_between(d, 0, a1, 1, 0, 0));
        log.tidy();
        assert_eq!(log.day(d).len(), 1);
        assert_eq!(log.day(d)[0].lines[0].text, "a1");
    }

    #[test]
    fn survives_a_crash_in_the_middle_of_a_save() {
        let dir = temp_dir("crash");
        let mut s = Store::load(&dir).0;
        let list = s.boards.boards[0].lists[0].id;
        s.boards.add_card(list, "Árvíztűrő tükörfúrógép").unwrap();
        s.save_boards().unwrap();
        let good = s.boards.clone();

        // The next save dies halfway through writing.
        s.boards.add_card(list, "never saved").unwrap();
        let bytes = serde_json::to_vec_pretty(&s.boards).unwrap();
        let r = write_atomic_with(&dir.join("boards.json"), |f| {
            f.write_all(&bytes[..bytes.len() / 2])?;
            Err(io::Error::other("power cut"))
        });
        assert!(r.is_err());
        assert!(dir.join("boards.json.tmp").exists(), "the half-written file is left behind");

        let (back, warnings) = Store::load(&dir);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back.boards, good);
        // And the next save goes through over the leftover.
        back.save_boards().unwrap();
        assert_eq!(Store::load(&dir).0.boards, good);
    }

    #[test]
    fn drag_and_drop_keeps_card_order_after_restart() {
        let dir = temp_dir("order");
        let mut s = Store::load(&dir).0;
        let (todo, doing) = (s.boards.boards[0].lists[0].id, s.boards.boards[0].lists[1].id);
        let ids: Vec<Id> = ["a", "b", "c", "d"].iter().map(|t| s.boards.add_card(todo, t).unwrap()).collect();
        // Within the list: d to the top; across lists: b into Doing; lists swapped.
        assert!(s.boards.move_card(ids[3], todo, Some(ids[0])));
        assert!(s.boards.move_card(ids[1], doing, None));
        assert!(s.boards.move_card(ids[2], doing, Some(ids[1])));
        assert!(s.boards.move_list(doing, Some(todo)));
        s.save_boards().unwrap();

        let back = Store::load(&dir).0;
        let titles = |l: &List| l.cards.iter().map(|c| c.title.clone()).collect::<Vec<_>>();
        let b = &back.boards.boards[0];
        assert_eq!(b.lists[0].name, "Doing");
        assert_eq!(titles(&b.lists[0]), ["c", "b"]);
        assert_eq!(titles(&b.lists[1]), ["d", "a"]);
    }

    #[test]
    fn inbox_lines_reach_the_log_once() {
        let dir = temp_dir("inbox");
        let d = NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        inbox_append(&dir, &InboxEntry { day: d, card: None, title: String::new(), topic: None, text: "Peti 1:1 megeszélés".into() }).unwrap();
        inbox_append(&dir, &InboxEntry { day: d, card: None, title: String::new(), topic: Some("sotet tema".into()), text: "Commit".into() }).unwrap();
        let mut s = Store::load(&dir).0;
        assert!(s.take_inbox().unwrap());
        assert!(!s.take_inbox().unwrap());
        let back = Store::load(&dir).0;
        let lines: Vec<(u8, &str)> = back.log.day(d)[0].lines.iter().map(|l| (l.depth, l.text.as_str())).collect();
        assert_eq!(lines, [(0, "Peti 1:1 megeszélés"), (0, "sotet tema"), (1, "Commit")]);
    }
}
