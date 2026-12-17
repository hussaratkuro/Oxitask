//! The window: state, saving after every change, undo, shortcuts, the top bar,
//! settings, and the screenshot and self-test runs.

use crate::Mode;
use crate::daylog::{self, EditState};
use crate::model::{self, Boards, Id, Log, Store};
use crate::theme::{Palette, Watcher};
use chrono::{Duration as Days, NaiveDate};
use eframe::egui::{self, Color32, Key, Modifiers, RichText, Stroke, vec2};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Board,
    Today,
    Week,
    Notes,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    Card(Id),
    List(Id),
}

pub struct ReportState {
    pub day: NaiveDate,
    pub text: String,
}

#[derive(Clone)]
struct Snap {
    boards: Boards,
    log: Log,
    notes: model::Notes,
}

impl Snap {
    fn of(s: &Store) -> Snap {
        Snap { boards: s.boards.clone(), log: s.log.clone(), notes: s.notes.clone() }
    }
}

/// What the self-test run does and saw.
#[derive(Default)]
struct SelfTest {
    path: std::path::PathBuf,
    frame: u32,
    steps: Vec<(String, bool, String)>,
    from: Option<egui::Pos2>,
    to: Option<egui::Pos2>,
}

pub struct App {
    pub store: Store,
    pub pal: Palette,
    watcher: Watcher,
    pub view: View,
    pub board: Id,
    pub search: String,
    pub filter: Vec<Id>,
    pub open_card: Option<Id>,
    pub card_day: NaiveDate,
    pub day: NaiveDate,
    pub report: Option<ReportState>,
    pub settings_open: bool,
    pub help_open: bool,
    pub show_archive: bool,
    pub drag: Option<Drag>,
    pub drag_grab: egui::Vec2,
    pub drag_size: egui::Vec2,
    /// Where things were drawn last frame, for dropping and the self-test.
    pub card_rects: HashMap<Id, egui::Rect>,
    pub list_rects: Vec<(Id, egui::Rect)>,
    pub hover_card: Option<Id>,
    pub quick_add: Option<Id>,
    pub quick_text: String,
    pub new_list: Option<String>,
    pub rename_list: Option<(Id, String)>,
    pub rename_board: Option<String>,
    pub confirm: Option<(String, Confirm)>,
    pub edit: EditState,
    pub loose_text: String,
    pub focus_search: bool,
    pub focus_loose: bool,
    pub focus_quick: bool,
    pub checklist_text: String,
    pub notes_ui: crate::notes::NoteState,
    toast: Option<(String, Instant, bool)>,
    /// The phone app: what it did, as it comes in; the pairing code while shown.
    phone: Option<std::sync::mpsc::Receiver<crate::phone::Heard>>,
    pair_qr: Option<egui::TextureHandle>,
    dirty_boards: bool,
    dirty_log: bool,
    dirty_notes: bool,
    dirty_settings: bool,
    structural: bool,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last: Snap,
    last_push: Instant,
    last_poll: Instant,
    shot: Option<(std::path::PathBuf, u32)>,
    shot_rx: Option<Receiver<Result<(), String>>>,
    test: Option<SelfTest>,
    pub demo: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Confirm {
    DeleteCard(Id),
    DeleteList(Id),
    DeleteBoard(Id),
    DeleteNote(Id),
}

impl App {
    pub fn new(ctx: &egui::Context, mode: Mode) -> Self {
        crate::sysfont::install(ctx, egui::FontDefinitions::default());
        let demo = !matches!(mode, Mode::Normal);
        let dir = if demo { std::env::temp_dir().join(format!("oxitask-demo-{}", std::process::id())) } else { model::default_dir() };
        if demo {
            std::fs::remove_dir_all(&dir).ok();
            demo_store(&dir);
        }
        let (mut store, warnings) = Store::load(&dir);
        if !dir.join("settings.json").exists() {
            store.save_settings().ok();
        }
        store.take_inbox().ok();
        let watcher = Watcher::new();
        let pal = watcher.palette;
        pal.apply(ctx);
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = vec2(8.0, 6.0);
            s.spacing.button_padding = vec2(8.0, 4.0);
        });
        let board = store.settings.board.filter(|b| store.boards.board(*b).is_some()).unwrap_or_else(|| store.boards.boards[0].id);
        let today = model::today(&store.settings);
        let last = Snap::of(&store);
        let mut app = App {
            store,
            pal,
            watcher,
            view: View::Board,
            board,
            search: String::new(),
            filter: Vec::new(),
            open_card: None,
            card_day: today,
            day: today,
            report: None,
            settings_open: false,
            help_open: false,
            show_archive: false,
            drag: None,
            drag_grab: egui::Vec2::ZERO,
            drag_size: egui::Vec2::ZERO,
            card_rects: HashMap::new(),
            list_rects: Vec::new(),
            hover_card: None,
            quick_add: None,
            quick_text: String::new(),
            new_list: None,
            rename_list: None,
            rename_board: None,
            confirm: None,
            edit: EditState::default(),
            loose_text: String::new(),
            focus_search: false,
            focus_loose: false,
            focus_quick: false,
            checklist_text: String::new(),
            notes_ui: Default::default(),
            toast: None,
            phone: (!demo).then(|| crate::phone::start(ctx, &dir)),
            pair_qr: None,
            dirty_boards: false,
            dirty_log: false,
            dirty_notes: false,
            dirty_settings: false,
            structural: false,
            undo: Vec::new(),
            redo: Vec::new(),
            last,
            last_push: Instant::now(),
            last_poll: Instant::now(),
            shot: None,
            shot_rx: None,
            test: None,
            demo,
        };
        if let Some(w) = warnings.into_iter().next() {
            app.say(w, false);
        }
        match mode {
            Mode::Screenshot(p) => {
                app.shot = Some((p, 0));
                // OXITASK_SHOT_VIEW picks what the picture shows.
                match std::env::var("OXITASK_SHOT_VIEW").unwrap_or_default().as_str() {
                    "today" => app.view = View::Today,
                    "week" => app.view = View::Week,
                    "notes" => app.view = View::Notes,
                    "report" => app.open_report(app.today()),
                    "card" => app.open_card = app.store.boards.find_cards("Sötét téma").first().map(|c| c.0),
                    _ => {}
                }
            }
            Mode::SelfTest(p) => app.test = Some(SelfTest { path: p, ..Default::default() }),
            Mode::Normal => {}
        }
        app
    }

    pub fn today(&self) -> NaiveDate {
        model::today(&self.store.settings)
    }

    pub fn say(&mut self, text: impl Into<String>, ok: bool) {
        self.toast = Some((text.into(), Instant::now(), ok));
    }

    /// Something on the board changed (true: a step of its own for undo).
    pub fn boards_changed(&mut self, structural: bool) {
        self.dirty_boards = true;
        self.structural |= structural;
    }

    pub fn log_changed(&mut self, structural: bool) {
        self.dirty_log = true;
        self.structural |= structural;
    }

    pub fn notes_changed(&mut self, structural: bool) {
        self.dirty_notes = true;
        self.structural |= structural;
    }

    pub fn settings_changed(&mut self) {
        self.dirty_settings = true;
    }

    pub fn board_ref(&self) -> &model::Board {
        self.store.boards.board(self.board).unwrap_or(&self.store.boards.boards[0])
    }

    pub fn board_mut(&mut self) -> &mut model::Board {
        let id = self.board_ref().id;
        self.store.boards.board_mut(id).unwrap()
    }

    pub fn copy(&mut self, ctx: &egui::Context, text: String, what: &str) {
        ctx.copy_text(text);
        self.say(format!("Copied {what}"), true);
    }

    pub fn open_report(&mut self, day: NaiveDate) {
        let text = crate::report::for_day(&self.store, day);
        self.report = Some(ReportState { day, text });
    }

    /// The report button: builds the day's message, shows it and copies it.
    pub fn report_now(&mut self, ctx: &egui::Context, day: NaiveDate) {
        self.open_report(day);
        let text = self.report.as_ref().unwrap().text.clone();
        self.copy(ctx, text, &format!("the report for {}", day.format("%m.%d")));
    }

    /// Adds a line on a card (or a loose one) and focuses it.
    pub fn log_line(&mut self, day: NaiveDate, card: Option<Id>, text: &str) -> Id {
        let title = card.and_then(|c| self.store.boards.card(c)).map(|c| c.title.clone()).unwrap_or_default();
        let (_, id) = self.store.log.add_line(day, card.map(|c| (c, title.as_str())), text);
        self.log_changed(true);
        id
    }

    /// The card action: today's branch name, copied. (Messages are kept
    /// apart from the board, so nothing is written into them.)
    pub fn make_branch(&mut self, ctx: &egui::Context, card: Id) {
        let Some(title) = self.store.boards.card(card).map(|c| c.title.clone()) else { return };
        let name = model::branch_name(self.today(), &self.store.settings.user, &title);
        ctx.copy_text(name.clone());
        self.say(format!("Copied {name}"), true);
    }

    pub fn undo(&mut self, redo: bool) {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(s) = from.pop() else {
            self.say(if redo { "Nothing to redo" } else { "Nothing to undo" }, false);
            return;
        };
        to.push(Snap::of(&self.store));
        self.store.boards = s.boards.clone();
        self.store.log = s.log.clone();
        self.store.notes = s.notes.clone();
        self.last = s;
        self.dirty_boards = true;
        self.dirty_log = true;
        self.dirty_notes = true;
        if self.open_card.is_some_and(|c| self.store.boards.card(c).is_none()) {
            self.open_card = None;
        }
        if self.store.boards.board(self.board).is_none() {
            self.board = self.store.boards.boards[0].id;
        }
        self.say(if redo { "Redone" } else { "Undone" }, true);
        // Saved now, without becoming an undo step itself.
        self.save(true);
    }

    /// Saves what changed. Typing within a second counts as one undo step.
    fn save(&mut self, restoring: bool) {
        if !(self.dirty_boards || self.dirty_log || self.dirty_notes || self.dirty_settings) {
            return;
        }
        if !restoring && (self.dirty_boards || self.dirty_log || self.dirty_notes) {
            if self.structural || self.last_push.elapsed() > Duration::from_secs(1) {
                self.undo.push(self.last.clone());
                if self.undo.len() > 200 {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            self.last_push = Instant::now();
            self.last = Snap::of(&self.store);
        }
        self.structural = false;
        let mut err = None;
        if self.dirty_boards {
            match self.store.save_boards() {
                Ok(()) => self.dirty_boards = false,
                Err(e) => err = Some(e),
            }
        }
        if self.dirty_log {
            self.store.log.tidy();
            match self.store.save_log() {
                Ok(()) => self.dirty_log = false,
                Err(e) => err = Some(e),
            }
        }
        if self.dirty_notes {
            match self.store.save_notes() {
                Ok(()) => self.dirty_notes = false,
                Err(e) => err = Some(e),
            }
        }
        if self.dirty_settings {
            match self.store.save_settings() {
                Ok(()) => self.dirty_settings = false,
                Err(e) => err = Some(e),
            }
        }
        if let Some(e) = err {
            self.say(format!("Couldn't save, trying again: {e}"), false);
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let modal = self.open_card.is_some() || self.report.is_some() || self.settings_open || self.help_open || self.confirm.is_some();
        let cmd = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        let cmd_shift = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, k));
        let plain = |k: Key| !typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));

        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.drag.take().is_some() {
            } else if self.confirm.take().is_some() || std::mem::take(&mut self.help_open) || std::mem::take(&mut self.settings_open) {
            } else if self.report.take().is_some() || self.open_card.take().is_some() {
            } else if self.quick_add.take().is_some() || self.new_list.take().is_some() || self.rename_list.take().is_some() {
            } else if !self.search.is_empty() || !self.filter.is_empty() {
                self.search.clear();
                self.filter.clear();
            }
            ctx.memory_mut(|m| m.stop_text_input());
        }
        if !typing && (cmd_shift(Key::Z) || cmd(Key::Y)) {
            self.undo(true);
        } else if !typing && cmd(Key::Z) {
            self.undo(false);
        }
        if cmd(Key::F) || (!modal && plain(Key::Slash)) {
            self.view = if matches!(self.view, View::Week | View::Notes) { View::Board } else { self.view };
            self.focus_search = true;
        }
        if cmd(Key::Num1) {
            self.view = View::Board;
        }
        if cmd(Key::Num2) {
            self.view = View::Today;
        }
        if cmd(Key::Num3) {
            self.view = View::Week;
        }
        if cmd(Key::Num4) {
            self.view = View::Notes;
        }
        if cmd(Key::M) {
            self.open_card = None;
            self.view = View::Notes;
            crate::notes::new_note(self);
        }
        if cmd(Key::R) {
            let d = if self.view == View::Today { self.day } else { self.today() };
            self.report_now(ctx, d);
        }
        if cmd(Key::L) {
            self.open_card = None;
            self.view = View::Today;
            self.day = self.today();
            self.focus_loose = true;
        }
        if cmd(Key::Comma) {
            self.settings_open = !self.settings_open;
        }
        if cmd(Key::PageDown) || cmd(Key::PageUp) {
            let down = ctx.input(|i| i.key_down(Key::PageDown));
            let bs = &self.store.boards.boards;
            if let Some(i) = bs.iter().position(|b| b.id == self.board) {
                let n = bs.len();
                self.board = bs[if down { (i + 1) % n } else { (i + n - 1) % n }].id;
                self.store.settings.board = Some(self.board);
                self.settings_changed();
            }
        }
        if modal {
            return;
        }
        if plain(Key::F1) || (!typing && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Questionmark) || i.consume_key(Modifiers::NONE, Key::Questionmark))) {
            self.help_open = true;
        }
        if cmd(Key::N) || plain(Key::N) {
            self.view = View::Board;
            self.quick_add = self.board_ref().lists.first().map(|l| l.id);
            self.focus_quick = true;
        }
        if self.view != View::Board {
            return;
        }
        // The card under the mouse.
        let Some(card) = self.hover_card else { return };
        if plain(Key::Enter) || plain(Key::E) {
            self.open_card = Some(card);
            self.card_day = self.today();
        }
        if plain(Key::C) {
            if let Some(c) = self.store.boards.card_mut(card) {
                c.archived = true;
                self.boards_changed(true);
                self.say("Card archived (Ctrl+Z brings it back)", true);
            }
        }
        if plain(Key::B) {
            self.make_branch(ctx, card);
        }
        if plain(Key::D) {
            let t = self.today();
            if let Some(c) = self.store.boards.card_mut(card) {
                c.due = if c.due == Some(t) { None } else { Some(t) };
                self.boards_changed(true);
            }
        }
        let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (n, k) in digits.into_iter().enumerate() {
            if plain(k) {
                if let Some(l) = self.board_ref().labels.get(n).map(|l| l.id) {
                    if let Some(c) = self.store.boards.card_mut(card) {
                        if let Some(p) = c.labels.iter().position(|x| *x == l) {
                            c.labels.remove(p);
                        } else {
                            c.labels.push(l);
                        }
                        self.boards_changed(true);
                    }
                }
            }
        }
        let alt = |k: Key| !typing && ctx.input_mut(|i| i.consume_key(Modifiers::ALT, k));
        let Some((bi, li, ci)) = self.store.boards.locate(card) else { return };
        let lists = &self.store.boards.boards[bi].lists;
        let list = lists[li].id;
        let moved = if alt(Key::ArrowLeft) && li > 0 {
            self.store.boards.move_card(card, lists[li - 1].id, None)
        } else if alt(Key::ArrowRight) && li + 1 < lists.len() {
            self.store.boards.move_card(card, lists[li + 1].id, None)
        } else if alt(Key::ArrowUp) && ci > 0 {
            let before = lists[li].cards[..ci].iter().rev().find(|c| !c.archived).map(|c| c.id);
            before.is_some() && self.store.boards.move_card(card, list, before)
        } else if alt(Key::ArrowDown) {
            let rest: Vec<Id> = lists[li].cards[ci + 1..].iter().filter(|c| !c.archived).map(|c| c.id).collect();
            !rest.is_empty() && self.store.boards.move_card(card, list, rest.get(1).copied())
        } else {
            false
        };
        if moved {
            self.boards_changed(true);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("Oxitask").strong().size(17.0).color(pal.mauve));
            ui.add_space(6.0);
            // Boards.
            let name = self.board_ref().name.clone();
            egui::ComboBox::from_id_salt("board").selected_text(RichText::new(&name).strong()).width(170.0).show_ui(ui, |ui| {
                let boards: Vec<(Id, String)> = self.store.boards.boards.iter().map(|b| (b.id, b.name.clone())).collect();
                for (id, n) in boards {
                    if ui.selectable_label(id == self.board, n).clicked() {
                        self.board = id;
                        self.view = View::Board;
                        self.store.settings.board = Some(id);
                        self.settings_changed();
                    }
                }
                ui.separator();
                if ui.button("➕ New board").clicked() {
                    let id = self.store.boards.add_board("New board");
                    self.board = id;
                    self.rename_board = Some("New board".into());
                    self.boards_changed(true);
                }
                if ui.button("✏ Rename this board").clicked() {
                    self.rename_board = Some(name.clone());
                }
                if self.store.boards.boards.len() > 1 && ui.button("🗑 Delete this board…").clicked() {
                    self.confirm = Some((format!("Delete the board \"{name}\" and all its cards?"), Confirm::DeleteBoard(self.board)));
                }
            });
            ui.add_space(4.0);
            for (v, label, tip) in [(View::Board, "Board", "Ctrl+1"), (View::Today, "Messages", "Ctrl+2"), (View::Week, "Week", "Ctrl+3"), (View::Notes, "Notes", "Ctrl+4")] {
                let on = self.view == v;
                let b = egui::Button::new(RichText::new(label).color(if on { pal.on_accent } else { pal.text })).fill(if on { pal.mauve } else { pal.surface0 });
                if ui.add(b).on_hover_text(tip).clicked() {
                    self.view = v;
                    if v == View::Today {
                        self.day = self.today();
                    }
                }
            }
            ui.add_space(8.0);
            // The search gives way to the buttons after it, whose size depends on the font.
            let rest_id = egui::Id::unique("bar-rest");
            let rest: f32 = ui.data(|d| d.get_temp(rest_id)).unwrap_or(300.0);
            let s = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("🔍 Search  (Ctrl+F)").desired_width((ui.available_width() - rest).clamp(40.0, 170.0)));
            if std::mem::take(&mut self.focus_search) {
                s.request_focus();
            }
            if !self.search.is_empty() && ui.small_button("✕").on_hover_text("Clear the search").clicked() {
                self.search.clear();
            }
            // Label filter.
            let labels = self.board_ref().labels.clone();
            let title = if self.filter.is_empty() { "Labels ▾".to_string() } else { format!("Labels ({}) ▾", self.filter.len()) };
            let menu = ui.menu_button(title, |ui| {
                for l in &labels {
                    let mut on = self.filter.contains(&l.id);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(28.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, crate::board::label_color(&pal, l.color));
                        if ui.checkbox(&mut on, &l.name).changed() {
                            if on {
                                self.filter.push(l.id);
                            } else {
                                self.filter.retain(|x| *x != l.id);
                            }
                        }
                    });
                }
                if !self.filter.is_empty() && ui.button("Show all cards").clicked() {
                    self.filter.clear();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("⚙").on_hover_text("Settings (Ctrl+,)").clicked() {
                    self.settings_open = true;
                }
                if ui.button("⌨").on_hover_text("Keyboard shortcuts (?)").clicked() {
                    self.help_open = true;
                }
                let arch = egui::Button::new("🗄").selected(self.show_archive);
                if ui.add(arch).on_hover_text("Archived cards of this board").clicked() {
                    self.show_archive = !self.show_archive;
                }
                let rep = egui::Button::new(RichText::new("📋 Report").strong().color(pal.on_accent)).fill(pal.mauve);
                let rep = ui.add(rep).on_hover_text("Build today's message and copy it (Ctrl+R)");
                let used = menu.response.rect.right() - s.rect.right() + ui.max_rect().right() - rep.rect.left() + 20.0;
                if (used - rest).abs() > 1.0 {
                    ui.data_mut(|d| d.insert_temp(rest_id, used));
                    ui.ctx().request_repaint();
                }
                if rep.clicked() {
                    let d = if self.view == View::Today { self.day } else { self.today() };
                    self.report_now(&ctx, d);
                }
            });
        });
    }

    /// What was done on the phone since.
    fn take_phone(&mut self) {
        use crate::phone::Heard;
        let heard: Vec<Heard> = self.phone.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for h in heard {
            match h {
                Heard::Trouble(e) => self.say(e, false),
                Heard::Ops(ops) => {
                    let mut taken = crate::phone::Taken::load(&self.store.dir);
                    let before = taken.applied;
                    let (b, l, n) = crate::phone::apply(&mut self.store, &mut taken, &ops);
                    if taken.applied == before {
                        continue;
                    }
                    (self.dirty_boards, self.dirty_log, self.dirty_notes) = (self.dirty_boards | b, self.dirty_log | l, self.dirty_notes | n);
                    self.save(true);
                    self.last = Snap::of(&self.store);
                    if let Err(e) = taken.save(&self.store.dir) {
                        self.say(format!("Couldn't save: {e}"), false);
                    } else if b || l || n {
                        self.say("Took in the changes from the phone", true);
                    }
                }
            }
        }
    }

    fn phone_settings(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        let note = |ui: &mut egui::Ui, t: &str| ui.label(RichText::new(t).size(12.0).color(pal.subtext0));
        ui.label(RichText::new("Phone").strong());
        let Some(p) = crate::phone::pairing() else {
            self.pair_qr = None;
            note(ui, "Boards, the day log and notes in the Oxitask app on your phone; what's done there comes back here while this window is open.");
            if crate::sync::relay().is_none() {
                note(ui, "The sync relay isn't set up on this PC yet: run Oxisync's setup.sh once.");
            } else if ui.button("Pair a phone").clicked() {
                if let Err(e) = crate::phone::pair() {
                    self.say(e, false);
                }
            }
            return;
        };
        note(ui, "Scan the code in the Oxitask app on the phone. Whoever has the code can read and change your boards, so keep it to yourself.");
        ui.horizontal(|ui| {
            if ui.button(if self.pair_qr.is_some() { "Hide the code" } else { "Show the pairing code" }).clicked() {
                self.pair_qr = match self.pair_qr.take() {
                    Some(_) => None,
                    None => crate::qr::render(&p.uri("oxitask"), 1).and_then(|(_, total)| crate::qr::render(&p.uri("oxitask"), crate::qr::module_px(total, 280.0, ui.ctx().pixels_per_point()))).map(|(img, _)| {
                        ui.ctx().load_texture("pairing", egui::ColorImage::from_gray([img.width() as usize, img.height() as usize], img.as_raw()), egui::TextureOptions::NEAREST)
                    }),
                };
            }
            if ui.button(RichText::new("Unpair").color(pal.red)).on_hover_text("The relay forgets your boards, and the phone stops following").clicked() {
                self.pair_qr = None;
                match crate::phone::unpair() {
                    Ok(()) => self.say("The phone no longer follows", true),
                    Err(e) => self.say(format!("Unpaired here, but the relay's copy stays: {e}"), false),
                }
            }
        });
        if let Some(t) = &self.pair_qr {
            ui.vertical_centered(|ui| ui.add(egui::Image::new(t).fit_to_exact_size(t.size_vec2() / ui.ctx().pixels_per_point())));
        }
    }

    fn settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let pal = self.pal;
        let mut changed = false;
        let resp = egui::Modal::new(egui::Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading("Settings");
            ui.add_space(6.0);
            egui::Grid::new("settings-grid").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                ui.label("Your user name");
                changed |= ui.add(egui::TextEdit::singleline(&mut self.store.settings.user).desired_width(200.0)).changed();
                ui.end_row();
                ui.label("");
                let t = self.today();
                ui.label(RichText::new(format!("Branches look like {}", model::branch_name(t, &self.store.settings.user, "Sötét téma"))).size(12.0).color(pal.subtext0));
                ui.end_row();
                ui.label("A new day starts at");
                changed |= ui.add(egui::Slider::new(&mut self.store.settings.day_start_hour, 0..=12).suffix(":00")).on_hover_text("Work logged before this hour still counts for the day before").changed();
                ui.end_row();
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Snippets").strong());
            ui.label(RichText::new("Lines you log often; one click adds them.").size(12.0).color(pal.subtext0));
            let mut remove = None;
            let n = self.store.settings.snippets.len();
            for i in 0..n {
                ui.horizontal(|ui| {
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.store.settings.snippets[i]).desired_width(340.0)).changed();
                    if ui.add_enabled(i > 0, egui::Button::new("⬆").small()).clicked() {
                        self.store.settings.snippets.swap(i, i - 1);
                        changed = true;
                    }
                    if ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.store.settings.snippets.remove(i);
                changed = true;
            }
            if ui.button("➕ Add a snippet").clicked() {
                self.store.settings.snippets.push(String::new());
                changed = true;
            }
            ui.add_space(8.0);
            self.phone_settings(ui);
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Your data: {}", self.store.dir.display())).size(12.0).color(pal.subtext0));
            ui.horizontal(|ui| {
                if ui.button("Open the data folder").clicked() {
                    std::process::Command::new("xdg-open").arg(&self.store.dir).spawn().ok();
                }
                if ui.add(egui::Button::new("Close").fill(pal.surface1)).clicked() {
                    self.settings_open = false;
                }
            });
        });
        if resp.should_close() {
            self.settings_open = false;
        }
        if changed {
            self.settings_changed();
        }
    }

    fn help(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let pal = self.pal;
        let resp = egui::Modal::new(egui::Id::unique("help")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading("Keyboard shortcuts");
            let rows = [
                ("Ctrl+1 / 2 / 3 / 4", "Board, Messages, Week, Notes"),
                ("Ctrl+M", "New meeting note"),
                ("Ctrl+R", "End-of-day report (built and copied)"),
                ("Ctrl+L", "New topic in today's message"),
                ("Ctrl+F or /", "Search"),
                ("N", "Add a card to the first list"),
                ("Ctrl+Z / Ctrl+Shift+Z", "Undo / redo"),
                ("Ctrl+PageUp / PageDown", "Previous / next board"),
                ("Ctrl+,", "Settings"),
                ("Esc", "Close, cancel, clear the search"),
                ("", ""),
                ("Mouse over a card:", ""),
                ("Enter or E", "Open it"),
                ("B", "Copy its branch name"),
                ("C", "Archive it"),
                ("D", "Due today (again: no due date)"),
                ("1 … 9", "Turn a label on or off"),
                ("Alt+arrows", "Move it to the next list or up and down"),
                ("", ""),
                ("In a message:", ""),
                ("Enter", "New line"),
                ("Tab / Shift+Tab", "Put under the line above / back out"),
                ("Alt+Up / Down", "Move the line (with what is under it)"),
                ("Up / Down", "Previous / next line"),
                ("Backspace at the start", "Join with the line above"),
            ];
            egui::Grid::new("keys").num_columns(2).spacing(vec2(18.0, 3.0)).show(ui, |ui| {
                for (k, v) in rows {
                    ui.label(RichText::new(k).monospace().color(pal.mauve));
                    ui.label(v);
                    ui.end_row();
                }
            });
            if ui.button("Close").clicked() {
                self.help_open = false;
            }
        });
        if resp.should_close() {
            self.help_open = false;
        }
    }

    fn confirm(&mut self, ctx: &egui::Context) {
        let Some((q, what)) = self.confirm.clone() else { return };
        let pal = self.pal;
        let mut answer = None;
        let resp = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(q).strong());
            ui.add_space(4.0);
            ui.label(RichText::new("Ctrl+Z brings it back.").size(12.0).color(pal.subtext0));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Delete").color(Color32::WHITE)).fill(pal.red)).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if resp.should_close() {
            answer.get_or_insert(false);
        }
        let Some(yes) = answer else { return };
        self.confirm = None;
        if !yes {
            return;
        }
        let b = &mut self.store.boards;
        match what {
            Confirm::DeleteCard(id) => {
                if let Some((bi, li, ci)) = b.locate(id) {
                    b.boards[bi].lists[li].cards.remove(ci);
                    self.open_card = None;
                }
            }
            Confirm::DeleteList(id) => {
                if let Some((bi, li)) = b.locate_list(id) {
                    b.boards[bi].lists.remove(li);
                }
            }
            Confirm::DeleteBoard(id) => {
                b.boards.retain(|x| x.id != id);
                self.board = b.boards[0].id;
            }
            Confirm::DeleteNote(id) => {
                self.store.notes.notes.retain(|n| n.id != id);
                self.notes_changed(true);
                return;
            }
        }
        self.boards_changed(true);
    }

    fn rename_board_modal(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.rename_board.take() else { return };
        let mut done = false;
        let resp = egui::Modal::new(egui::Id::unique("rename-board")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Board name").strong());
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) || ui.button("Save").clicked() {
                done = true;
            }
        });
        if done && !name.trim().is_empty() {
            self.board_mut().name = name.trim().to_string();
            self.boards_changed(true);
        } else if !done && !resp.should_close() {
            self.rename_board = Some(name);
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some((text, at, ok)) = &self.toast else { return };
        if at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        let pal = self.pal;
        let color = if *ok { pal.green } else { pal.red };
        egui::Area::new(egui::Id::unique("toast")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
            egui::Frame::new().fill(pal.surface0).stroke(Stroke::new(1.0, color)).corner_radius(8).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.label(RichText::new(text.as_str()).color(pal.text));
            });
        });
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.shot else { return };
        *frames += 1;
        ctx.request_repaint();
        if *frames == 120 {
            let (tx, rx) = channel();
            let path = path.clone();
            ctx.request_screenshot(move |img| {
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d).ok();
                }
                let r = image::save_buffer(&path, &bytes, img.size[0] as u32, img.size[1] as u32, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string());
                tx.send(r).ok();
            });
            self.shot_rx = Some(rx);
        }
        if let Some(r) = self.shot_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if let Err(e) = r {
                eprintln!("oxitask: screenshot failed: {e}");
            }
            self.finish(ctx);
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        if self.demo {
            std::fs::remove_dir_all(&self.store.dir).ok();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Scripted input for the self-test: drags a card to the next list, types
    /// a log line, builds the report and checks the result from the files.
    fn self_test_input(&mut self, raw: &mut egui::RawInput) {
        let Some(mut t) = self.test.take() else { return };
        self.self_test_step(&mut t, raw);
        self.test = Some(t);
    }

    fn self_test_step(&mut self, t: &mut SelfTest, raw: &mut egui::RawInput) {
        t.frame += 1;
        let f = t.frame;
        let card = self.store.boards.find_cards("Sötét téma").first().map(|c| c.0);
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        match f {
            30 => {
                let lists = &self.list_rects;
                let drawn_lists = lists.len();
                let drawn_cards = self.card_rects.len();
                let board = self.board_ref();
                let want_cards = board.lists.iter().flat_map(|l| &l.cards).filter(|c| !c.archived).count();
                let ok = drawn_lists == board.lists.len() && drawn_cards == want_cards && want_cards > 0;
                t.steps.push(("hud".into(), ok, format!("{drawn_lists} of {} lists and {drawn_cards} of {want_cards} cards drawn with labels, due dates and checklist progress", board.lists.len())));
                let (Some(c), Some(r)) = (card.and_then(|c| self.card_rects.get(&c)), lists.get(2)) else { return };
                t.from = Some(c.center());
                t.to = Some(egui::pos2(r.1.center().x, r.1.top() + 60.0));
                raw.events.push(egui::Event::PointerMoved(c.center()));
            }
            31 => raw.events.push(press(t.from.unwrap(), true)),
            32..=60 => {
                let k = (f - 31) as f32 / 29.0;
                let p = t.from.unwrap() + (t.to.unwrap() - t.from.unwrap()) * k;
                raw.events.push(egui::Event::PointerMoved(p));
            }
            61 => raw.events.push(press(t.to.unwrap(), false)),
            62 => raw.events.push(egui::Event::PointerMoved(egui::pos2(5.0, 5.0))),
            70 => {
                let (back, _) = Store::load(&self.store.dir);
                let review = &back.boards.boards[0].lists[2];
                let ok = card.is_some_and(|c| review.cards.first().map(|x| x.id) == Some(c));
                t.steps.push(("move".into(), ok, format!("dragged \"Sötét téma\" from Doing to the top of {} with the mouse; after reloading the files {} is first there", review.name, review.cards.first().map(|c| c.title.as_str()).unwrap_or("nothing"))));
                self.view = View::Today;
                self.day = self.today();
                self.focus_loose = true;
            }
            75 => {
                raw.events.push(egui::Event::Text("Önálló próba: árvíztűrő tükörfúrógép".into()));
            }
            76 => raw.events.push(key(Key::Enter, Modifiers::NONE)),
            // The topic leaves the cursor on an empty line under it: type, Enter, type, Tab.
            84 => raw.events.push(egui::Event::Text("gyerek sor".into())),
            86 => raw.events.push(key(Key::Enter, Modifiers::NONE)),
            88 => raw.events.push(egui::Event::Text("unoka".into())),
            90 => raw.events.push(key(Key::Tab, Modifiers::NONE)),
            // Two empty lines, then a click elsewhere: they must not stay.
            92 => raw.events.push(key(Key::Enter, Modifiers::NONE)),
            94 => raw.events.push(key(Key::Enter, Modifiers::NONE)),
            96 => self.focus_loose = true,
            100 => {
                let (back, _) = Store::load(&self.store.dir);
                let report = crate::report::for_day(&back, self.today());
                let tail: Vec<&str> = report.lines().rev().take(3).collect();
                let empty = back.log.day(self.today()).iter().flat_map(|b| &b.lines).filter(|l| l.text.trim().is_empty()).count();
                let ok = empty == 0 && tail == ["            - unoka", "        - gyerek sor:", "    - Önálló próba: árvíztűrő tükörfúrógép:"] && report.starts_with(&self.today().format("%m.%d %a:").to_string()) && report.contains("    - Sötét téma:\n");
                t.steps.push(("act".into(), ok, format!("in Messages typed a topic with accents and Enter, then \"gyerek sor\", Enter, \"unoka\", Tab, Enter twice and clicked away; {empty} empty lines were saved and the message ends with {tail:?}")));
            }
            102 => {
                // A log line dragged from one card's log into another's.
                let find = |s: &Self, t: &str| s.store.log.day(s.today()).iter().flat_map(|b| &b.lines).find(|l| l.text == t).and_then(|l| s.edit.handles.get(&l.id)).copied();
                let (Some(a), Some(b)) = (find(self, "Commit"), find(self, "Jóváhagyta")) else { return };
                t.from = Some(a.center());
                t.to = Some(egui::pos2(b.center().x + 40.0, b.center().y - 4.0));
                raw.events.push(egui::Event::PointerMoved(a.center()));
            }
            103 => raw.events.push(press(t.from.unwrap(), true)),
            104..=124 => {
                let k = (f - 103) as f32 / 21.0;
                raw.events.push(egui::Event::PointerMoved(t.from.unwrap() + (t.to.unwrap() - t.from.unwrap()) * k));
            }
            125 => raw.events.push(press(t.to.unwrap(), false)),
            135 => {
                let (back, _) = Store::load(&self.store.dir);
                let lines: Vec<(u8, String)> = back.log.day(self.today()).iter().flat_map(|b| &b.lines).map(|l| (l.depth, l.text.clone())).collect();
                let at: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.1 == "Commit").map(|(i, _)| i).collect();
                let ok = at.len() == 1 && lines[at[0]].0 == 1 && lines.get(at[0] + 1).is_some_and(|n| n.1 == "Jóváhagyta") && lines[..at[0]].iter().rev().find(|l| l.0 == 0).is_some_and(|t| t.1 == "Kiadás az új módszerrel");
                t.steps.push(("drag-line".into(), ok, format!("dragged \"Commit\" by its dots from under Sötét téma to under Kiadás az új módszerrel, before Jóváhagyta; after reloading it is line {} at level {}", at.first().map(|i| i + 1).unwrap_or(0), at.first().map(|i| lines[*i].0).unwrap_or(0))));
            }
            // A stroke drawn on a meeting note with the pointer, as a pen would.
            136 => self.view = View::Notes,
            140 => {
                let Some(r) = self.notes_ui.canvas else { return };
                t.from = Some(r.left_top() + vec2(60.0, 200.0));
                t.to = Some(r.left_top() + vec2(300.0, 260.0));
                raw.events.push(egui::Event::PointerMoved(t.from.unwrap()));
            }
            141 => raw.events.push(press(t.from.unwrap(), true)),
            142..=155 => {
                let k = (f - 141) as f32 / 14.0;
                raw.events.push(egui::Event::PointerMoved(t.from.unwrap() + (t.to.unwrap() - t.from.unwrap()) * k));
            }
            156 => raw.events.push(press(t.to.unwrap(), false)),
            162 => {
                let (back, _) = Store::load(&self.store.dir);
                let n = back.notes.notes.first();
                let ink = n.map(|n| n.ink.len()).unwrap_or(0);
                let pts = n.and_then(|n| n.ink.last()).map(|s| s.points.len()).unwrap_or(0);
                let ok = ink == 3 && pts >= 8;
                t.steps.push(("draw".into(), ok, format!("in Notes drew a line on the meeting note's drawing area; after reloading the note has {ink} strokes (2 before) and the new one has {pts} points")));
            }
            170 => {
                let json = serde_json::json!({
                    "version": 1,
                    "steps": t.steps.iter().map(|(s, p, d)| serde_json::json!({"step": s, "passed": p, "detail": d})).collect::<Vec<_>>(),
                });
                if let Some(d) = t.path.parent() {
                    std::fs::create_dir_all(d).ok();
                }
                std::fs::write(&t.path, serde_json::to_string_pretty(&json).unwrap()).ok();
            }
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.self_test_input(raw);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_poll.elapsed() >= Duration::from_secs(1) {
            self.last_poll = Instant::now();
            if self.watcher.poll() {
                self.pal = self.watcher.palette;
                self.pal.apply(ctx);
            }
            // Lines logged from the command line.
            self.save(false);
            if let Ok(true) = self.store.take_inbox() {
                self.last = Snap::of(&self.store);
                self.say("New log lines came in", true);
            }
            self.take_phone();
            let t = self.today();
            if self.view != View::Today && self.day != t {
                self.day = t;
            }
        }
        self.keys(ctx);
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.test.as_ref().is_some_and(|t| t.frame >= 170) {
            self.finish(ctx);
        }
        if self.test.is_some() {
            ctx.request_repaint();
        }
        self.screenshot(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        egui::Panel::top("top").exact_size(50.0).frame(egui::Frame::NONE.fill(pal.mantle).inner_margin(egui::Margin::symmetric(12, 0))).show(ui, |ui| self.top_bar(ui));
        if self.show_archive {
            egui::Panel::right("archive").default_size(280.0).frame(egui::Frame::NONE.fill(pal.mantle).inner_margin(10)).show(ui, |ui| crate::board::archive(self, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.base)).show(ui, |ui| match self.view {
            View::Board => crate::board::board(self, ui),
            View::Today => daylog::today_view(self, ui),
            View::Week => daylog::week_view(self, ui),
            View::Notes => crate::notes::notes_view(self, ui),
        });
        crate::board::card_modal(self, &ctx);
        daylog::report_modal(self, &ctx);
        self.settings(&ctx);
        self.help(&ctx);
        self.confirm(&ctx);
        self.rename_board_modal(&ctx);
        self.toast(&ctx);
        // A line let go of anywhere else is dropped nowhere.
        if ctx.input(|i| !i.pointer.primary_down()) {
            self.edit.drag = None;
        }
        self.save(false);
    }
}

fn key(key: Key, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

/// The board used for screenshots and the self-test (never your own data).
fn demo_store(dir: &std::path::Path) {
    let (mut s, _) = Store::load(dir);
    s.settings.user = "sam".into();
    let today = model::today(&s.settings);
    let b = &mut s.boards;
    b.boards[0].name = "Munka".into();
    let lists: Vec<Id> = b.boards[0].lists.iter().map(|l| l.id).collect();
    let labels: Vec<Id> = b.boards[0].labels.iter().map(|l| l.id).collect();
    let add = |b: &mut Boards, list: usize, title: &str, lab: &[usize], due: Option<i64>, checks: &[(&str, bool)], desc: &str| {
        let id = b.add_card(lists[list], title).unwrap();
        let c = b.card_mut(id).unwrap();
        c.labels = lab.iter().map(|i| labels[*i]).collect();
        c.due = due.map(|d| today + Days::days(d));
        c.checklist = checks.iter().map(|(t, d)| model::Check { text: t.to_string(), done: *d }).collect();
        c.desc = desc.into();
        id
    };
    add(b, 0, "Árvíztűrő tükörfúrógép teszt", &[1], Some(3), &[], "");
    add(b, 0, "Üdvözlő képernyő", &[0], None, &[("Sablon", true), ("Fordítás", false)], "");
    add(b, 0, "Táblázat rendezése", &[], None, &[], "");
    add(b, 1, "Sötét téma", &[2, 1], Some(0), &[("Színek", true), ("Menü", true), ("Teszt", false), ("Kiadás", false)], "Sötét témánál ne villanjon váltáskor.");
    add(b, 1, "Kiadás az új módszerrel", &[1], None, &[("Review", true), ("Szerver1", false), ("Szerver2", false)], "");
    add(b, 2, "Lista export PDF-be", &[3], Some(-1), &[], "Várunk a visszajelzésre.");
    add(b, 3, "Szerver frissítés", &[], None, &[("Mentés", true), ("Frissítés", true), ("Ellenőrzés", true)], "");
    b.add_board("Otthon");

    let l = &mut s.log;
    let put = |l: &mut Log, day, card: Option<(Id, &str)>, depth: u8, text: &str| {
        let (bi, _) = l.add_line(day, card, text);
        let lines = &mut l.days.get_mut(&day).unwrap()[bi].lines;
        lines.last_mut().unwrap().depth = depth;
    };
    let yesterday = today - Days::days(1);
    // The day's message, written as topics with details under them.
    for (day, depth, text) in [
        (yesterday, 0, "Üdvözlő képernyő"),
        (yesterday, 1, "Vázlat elkészítve"),
        (today, 0, "Sötét téma"),
        (today, 1, "Ne villanjon váltáskor"),
        (today, 2, "Közös színek: egy helyről"),
        (today, 2, "Ez a menüt is átszínezi -> Annával átbeszélve, így jó"),
        (today, 1, &format!("Új branch: {}", model::branch_name(today, "sam", "Sötét téma"))),
        (today, 1, "Commit"),
        (today, 0, "Peti 1:1 megeszélés"),
        (today, 0, "Kiadás az új módszerrel"),
        (today, 1, "Zoli-t beraktam reviewrnek"),
        (today, 1, "Jóváhagyta"),
        (today, 1, "Terminál"),
        (today, 2, "állapot ellenőrzés"),
        (today, 2, "frissítés"),
        (today, 1, "Mégegy ilyen kiadás"),
        (today, 0, "Gábor: Verziókezelő használat tutorial"),
    ] {
        put(l, day, None, depth, text);
    }
    let at = today.and_hms_opt(10, 0, 0).unwrap();
    let n = s.notes.add("Heti egyeztetés", at);
    let n = s.notes.get_mut(n).unwrap();
    n.text = "Jelen: Anna, Zoli, Gábor\n\n- Sötét téma: péntekre kész\n- Kiadás: Zoli nézi át\n- Kérdés: kell-e új szerver?".into();
    n.ink = crate::notes::demo_ink();
    s.save_notes().ok();
    s.save_boards().ok();
    s.save_log().ok();
    s.save_settings().ok();
}
