//! The board: lists side by side that scroll sideways, card tiles that are
//! dragged between and within lists, lists dragged by their header, quick add,
//! and the card's own window.

use crate::app::{App, Confirm, Drag};
use crate::model::{self, Card, Id, Label, List, fold};
use crate::theme::Palette;
use chrono::{Duration as Days, NaiveDate};
use eframe::egui::{self, Color32, FontId, Galley, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::sync::Arc;

pub const LIST_W: f32 = 272.0;
const GAP: f32 = 12.0;
const PAD: f32 = 8.0;

pub const LABEL_NAMES: [&str; 8] = ["Green", "Yellow", "Orange", "Red", "Purple", "Blue", "Teal", "Pink"];

pub fn label_color(p: &Palette, i: u8) -> Color32 {
    [p.green, p.yellow, p.peach, p.red, p.mauve, p.blue, p.teal, p.pink][i as usize % 8]
}

/// Does the card pass the search and the label filter?
pub fn visible(card: &Card, labels: &[Label], words: &[String], filter: &[Id]) -> bool {
    if card.archived || (!filter.is_empty() && !card.labels.iter().any(|l| filter.contains(l))) {
        return false;
    }
    if words.is_empty() {
        return true;
    }
    let mut hay = format!("{} {}", card.title, card.desc);
    for c in &card.checklist {
        hay.push(' ');
        hay.push_str(&c.text);
    }
    for l in labels.iter().filter(|l| card.labels.contains(&l.id)) {
        hay.push(' ');
        hay.push_str(&l.name);
    }
    let hay = fold(&hay);
    words.iter().all(|w| hay.contains(w.as_str()))
}

pub fn search_words(s: &str) -> Vec<String> {
    fold(s).split_whitespace().map(String::from).collect()
}

/// A card tile, measured: what's on it and how tall it is.
struct Tile {
    title: Arc<Galley>,
    labels: Vec<Color32>,
    badges: Vec<(Arc<Galley>, Color32)>,
    height: f32,
}

fn tile(ui: &Ui, pal: &Palette, card: &Card, labels: &[Label], list_done: bool, today: NaiveDate, w: f32) -> Tile {
    let p = ui.painter();
    let title = p.layout(card.title.clone(), FontId::proportional(14.5), pal.text, w - 2.0 * PAD);
    let labels: Vec<Color32> = labels.iter().filter(|l| card.labels.contains(&l.id)).map(|l| label_color(pal, l.color)).collect();
    let mut badges = Vec::new();
    let mut badge = |text: String, fg: Color32, bg: Color32| badges.push((p.layout_no_wrap(text, FontId::proportional(12.0), fg), bg));
    if let Some(d) = card.due {
        let (fg, bg) = if list_done {
            (pal.on_accent, pal.green)
        } else if d < today {
            (Color32::WHITE, pal.red)
        } else if d <= today + Days::days(1) {
            (crate::theme::contrasting(pal.yellow), pal.yellow)
        } else {
            (pal.subtext1, pal.surface1)
        };
        badge(format!("🕑 {}", d.format("%b %-d")), fg, bg);
    }
    let (done, all) = card.progress();
    if all > 0 {
        let complete = done == all;
        badge(format!("☑ {done}/{all}"), if complete { crate::theme::contrasting(pal.green) } else { pal.subtext1 }, if complete { pal.green } else { pal.surface1 });
    }
    if !card.desc.trim().is_empty() {
        badge("≡".into(), pal.subtext1, Color32::TRANSPARENT);
    }
    let mut h = PAD * 2.0 + title.size().y;
    if !labels.is_empty() {
        h += 12.0;
    }
    if !badges.is_empty() {
        h += 24.0;
    }
    Tile { title, labels, badges, height: h }
}

fn paint_tile(p: &egui::Painter, pal: &Palette, r: Rect, t: &Tile, hovered: bool, lifted: bool) {
    if lifted {
        p.rect_filled(r.translate(vec2(3.0, 5.0)), 8.0, Color32::from_black_alpha(90));
    }
    p.rect_filled(r, 8.0, if hovered || lifted { pal.surface1 } else { pal.surface0 });
    if hovered {
        p.rect_stroke(r, 8.0, Stroke::new(1.0, pal.mauve.gamma_multiply(0.8)), StrokeKind::Inside);
    }
    let mut y = r.top() + PAD;
    if !t.labels.is_empty() {
        let mut x = r.left() + PAD;
        for c in &t.labels {
            p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(40.0, 8.0)), 4.0, *c);
            x += 44.0;
        }
        y += 12.0;
    }
    p.galley(pos2(r.left() + PAD, y), t.title.clone(), pal.text);
    y += t.title.size().y + 6.0;
    let mut x = r.left() + PAD;
    for (g, bg) in &t.badges {
        let br = Rect::from_min_size(pos2(x, y), g.size() + vec2(10.0, 4.0));
        if *bg != Color32::TRANSPARENT {
            p.rect_filled(br, 4.0, *bg);
        }
        p.galley(br.min + vec2(5.0, 2.0), g.clone(), pal.text);
        x = br.right() + 6.0;
    }
}

/// Where a dragged card would land: (list, before which card).
fn card_drop(app: &App, at: Pos2) -> Option<(Id, Option<Id>)> {
    let (list, col) = app.list_rects.iter().min_by(|a, b| a.1.center().x.distance(at.x).total_cmp(&b.1.center().x.distance(at.x)))?;
    let board = app.board_ref();
    let l = board.lists.iter().find(|l| l.id == *list)?;
    let _ = col;
    let before = l.cards.iter().filter_map(|c| app.card_rects.get(&c.id).map(|r| (c.id, r))).find(|(_, r)| r.center().y > at.y).map(|(id, _)| id);
    Some((*list, before))
}

fn list_drop(app: &App, at: Pos2) -> Option<Id> {
    app.list_rects.iter().find(|(_, r)| r.center().x > at.x).map(|(id, _)| *id)
}

trait Distance {
    fn distance(self, o: f32) -> f32;
}
impl Distance for f32 {
    fn distance(self, o: f32) -> f32 {
        (self - o).abs()
    }
}

pub fn board(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let board = app.board_ref().clone();
    let today = app.today();
    let words = search_words(&app.search);
    let pointer = ctx.pointer_latest_pos();
    let released = ctx.input(|i| i.pointer.any_released() || !i.pointer.primary_down());

    // Dropping what is being dragged.
    let card_target = match (app.drag, pointer) {
        (Some(Drag::Card(_)), Some(p)) => card_drop(app, p),
        _ => None,
    };
    let list_target = match (app.drag, pointer) {
        (Some(Drag::List(_)), Some(p)) => Some(list_drop(app, p)),
        _ => None,
    };
    if released {
        match app.drag.take() {
            Some(Drag::Card(id)) => {
                if let Some((list, before)) = card_target {
                    if app.store.boards.move_card(id, list, before) {
                        app.boards_changed(true);
                    }
                }
            }
            Some(Drag::List(id)) => {
                if let Some(before) = list_target {
                    if app.store.boards.move_list(id, before) {
                        app.boards_changed(true);
                    }
                }
            }
            None => {}
        }
    }
    let dragging = app.drag;
    let mut card_rects: HashMap<Id, Rect> = HashMap::new();
    let mut list_rects: Vec<(Id, Rect)> = Vec::new();
    app.hover_card = None;

    if !words.is_empty() || !app.filter.is_empty() {
        let n: usize = board.lists.iter().flat_map(|l| &l.cards).filter(|c| visible(c, &board.labels, &words, &app.filter)).count();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(RichText::new(format!("{n} matching card{}", if n == 1 { "" } else { "s" })).color(pal.subtext0));
            if ui.small_button("Show all").clicked() {
                app.search.clear();
                app.filter.clear();
            }
        });
    }

    let full = ui.available_rect_before_wrap();
    egui::ScrollArea::horizontal().id_salt(("board", board.id)).auto_shrink([false; 2]).show(ui, |ui| {
        // Sideways scrolling while dragging near the edges.
        if let (Some(_), Some(p)) = (dragging, pointer) {
            let clip = ui.clip_rect();
            if p.x < clip.left() + 60.0 {
                ui.scroll_with_delta(vec2(14.0, 0.0));
            } else if p.x > clip.right() - 60.0 {
                ui.scroll_with_delta(vec2(-14.0, 0.0));
            }
            ctx.request_repaint();
        }
        ui.add_space(GAP);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.add_space(GAP);
            let h = (full.height() - 2.0 * GAP).max(200.0);
            let mut placed = false;
            for list in &board.lists {
                if list_target == Some(Some(list.id)) && !placed {
                    placeholder(ui, &pal, h.min(160.0));
                    placed = true;
                }
                if dragging == Some(Drag::List(list.id)) {
                    continue;
                }
                let r = ui.allocate_ui_with_layout(vec2(LIST_W, h), egui::Layout::top_down(egui::Align::Min), |ui| column(app, ui, &pal, list, &board.labels, &words, today, card_target, &mut card_rects, h)).response.rect;
                list_rects.push((list.id, r));
            }
            if list_target == Some(None) && !placed {
                placeholder(ui, &pal, h.min(160.0));
            }
            add_list(app, ui, &pal, board.id);
            ui.add_space(GAP);
        });
    });

    // What's being dragged follows the pointer.
    if let (Some(d), Some(p)) = (dragging, pointer) {
        let pos = p - app.drag_grab;
        egui::Area::new(egui::Id::unique("dragged")).order(egui::Order::Tooltip).fixed_pos(pos).interactable(false).show(&ctx, |ui| match d {
            Drag::Card(id) => {
                if let Some(c) = app.store.boards.card(id) {
                    let done = app.store.boards.list_of(id).is_some_and(|l| l.done);
                    let t = tile(ui, &pal, c, &board.labels, done, today, LIST_W - 2.0 * PAD - 4.0);
                    let (r, _) = ui.allocate_exact_size(vec2(LIST_W - 2.0 * PAD - 4.0, t.height), Sense::hover());
                    let p = ui.painter().clone();
                    paint_tile(&p, &pal, r.translate(vec2(0.0, 0.0)), &t, false, true);
                }
            }
            Drag::List(id) => {
                if let Some(l) = board.lists.iter().find(|l| l.id == id) {
                    egui::Frame::new().fill(pal.mantle).corner_radius(10).stroke(Stroke::new(1.0, pal.mauve)).inner_margin(10).show(ui, |ui| {
                        ui.set_width(LIST_W - 20.0);
                        ui.label(RichText::new(&l.name).strong());
                        ui.label(RichText::new(format!("{} cards", l.cards.iter().filter(|c| !c.archived).count())).color(pal.subtext0));
                    });
                }
            }
        });
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    app.card_rects = card_rects;
    app.list_rects = list_rects;
}

fn placeholder(ui: &mut Ui, pal: &Palette, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(LIST_W, h), Sense::hover());
    ui.painter().rect_filled(r, 10.0, pal.crust.gamma_multiply(0.6));
}

#[allow(clippy::too_many_arguments)]
fn column(
    app: &mut App,
    ui: &mut Ui,
    pal: &Palette,
    list: &List,
    labels: &[Label],
    words: &[String],
    today: NaiveDate,
    target: Option<(Id, Option<Id>)>,
    rects: &mut HashMap<Id, Rect>,
    h: f32,
) {
    let ctx = ui.ctx().clone();
    egui::Frame::new().fill(pal.mantle).corner_radius(10).inner_margin(PAD).show(ui, |ui| {
        ui.set_width(LIST_W - 2.0 * PAD);
        ui.set_max_height(h - 2.0 * PAD);
        // Header: drag it to move the list, double-click to rename.
        ui.horizontal(|ui| {
            if let Some((id, name)) = &mut app.rename_list
                && *id == list.id
            {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(LIST_W - 70.0));
                r.request_focus();
                if r.lost_focus() {
                    let (id, name) = app.rename_list.take().unwrap();
                    if !name.trim().is_empty() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                        if let Some((b, l)) = app.store.boards.locate_list(id) {
                            app.store.boards.boards[b].lists[l].name = name.trim().to_string();
                            app.boards_changed(true);
                        }
                    }
                }
            } else {
                let count = list.cards.iter().filter(|c| !c.archived).count();
                let title = RichText::new(&list.name).strong().size(14.5).color(pal.text);
                let r = ui.add(egui::Label::new(title).sense(Sense::click_and_drag()).selectable(false)).on_hover_text("Drag to move the list, double-click to rename");
                ui.label(RichText::new(count.to_string()).size(12.0).color(pal.overlay1));
                if list.done {
                    ui.label(RichText::new("✔").size(12.0).color(pal.green)).on_hover_text("Cards here count as finished");
                }
                if r.drag_started() {
                    app.drag = Some(Drag::List(list.id));
                    app.drag_grab = r.interact_pointer_pos().map(|p| p - ui.min_rect().min).unwrap_or(Vec2::ZERO);
                }
                if r.double_clicked() {
                    app.rename_list = Some((list.id, list.name.clone()));
                }
                if r.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| list_menu(app, ui, list));
            }
        });
        ui.add_space(4.0);
        let footer = 40.0;
        let max = (ui.available_height() - footer).max(60.0);
        let w = LIST_W - 2.0 * PAD - 4.0;
        let dragging_card = matches!(app.drag, Some(Drag::Card(_)));
        egui::ScrollArea::vertical().id_salt(("cards", list.id)).max_height(max).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            // Up and down while dragging near the ends of a long list.
            if let (true, Some(p)) = (dragging_card, ctx.pointer_latest_pos()) {
                let clip = ui.clip_rect();
                if clip.x_range().contains(p.x) {
                    if p.y < clip.top() + 30.0 && p.y > clip.top() - 20.0 {
                        ui.scroll_with_delta(vec2(0.0, 10.0));
                    } else if p.y > clip.bottom() - 30.0 && p.y < clip.bottom() + 20.0 {
                        ui.scroll_with_delta(vec2(0.0, -10.0));
                    }
                }
            }
            let gap = app.drag_size.y.max(36.0);
            let mut shown = 0;
            for card in &list.cards {
                if !visible(card, labels, words, &app.filter) {
                    continue;
                }
                if target == Some((list.id, Some(card.id))) {
                    let (r, _) = ui.allocate_exact_size(vec2(w, gap), Sense::hover());
                    ui.painter().rect_filled(r, 8.0, pal.crust.gamma_multiply(0.7));
                }
                if app.drag == Some(Drag::Card(card.id)) {
                    continue;
                }
                shown += 1;
                let t = tile(ui, pal, card, labels, list.done, today, w);
                let (r, resp) = ui.allocate_exact_size(vec2(w, t.height), Sense::click_and_drag());
                let hovered = resp.hovered() && app.drag.is_none();
                paint_tile(ui.painter(), pal, r, &t, hovered, false);
                rects.insert(card.id, r);
                if hovered {
                    app.hover_card = Some(card.id);
                }
                if resp.drag_started() {
                    app.drag = Some(Drag::Card(card.id));
                    app.drag_grab = resp.interact_pointer_pos().map(|p| p - r.min).unwrap_or(Vec2::ZERO);
                    app.drag_size = r.size();
                } else if resp.clicked() {
                    app.open_card = Some(card.id);
                    app.card_day = today;
                }
                resp.context_menu(|ui| card_menu(app, ui, card.id));
            }
            if target == Some((list.id, None)) {
                let (r, _) = ui.allocate_exact_size(vec2(w, gap), Sense::hover());
                ui.painter().rect_filled(r, 8.0, pal.crust.gamma_multiply(0.7));
            } else if shown == 0 && !dragging_card {
                ui.add_space(2.0);
            }
        });
        ui.add_space(4.0);
        quick_add(app, ui, pal, list.id);
    });
}

fn quick_add(app: &mut App, ui: &mut Ui, pal: &Palette, list: Id) {
    if app.quick_add != Some(list) {
        let b = egui::Button::new(RichText::new("+  Add a card").color(pal.subtext0)).frame(false).min_size(vec2(LIST_W - 2.0 * PAD, 26.0));
        if ui.add(b).clicked() {
            app.quick_add = Some(list);
            app.quick_text.clear();
            app.focus_quick = true;
        }
        return;
    }
    let r = ui.add(egui::TextEdit::singleline(&mut app.quick_text).hint_text("Title for this card…").desired_width(f32::INFINITY));
    if std::mem::take(&mut app.focus_quick) {
        r.request_focus();
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut add = enter;
    ui.horizontal(|ui| {
        add |= ui.add(egui::Button::new(RichText::new("Add card").color(pal.on_accent)).fill(pal.mauve)).clicked();
        if ui.button("✕").on_hover_text("Esc").clicked() {
            app.quick_add = None;
        }
    });
    if add {
        let title = app.quick_text.trim().to_string();
        if !title.is_empty() {
            app.store.boards.add_card(list, &title);
            app.boards_changed(true);
        }
        app.quick_text.clear();
        app.focus_quick = true;
    }
}

fn add_list(app: &mut App, ui: &mut Ui, pal: &Palette, board: Id) {
    egui::Frame::new().fill(pal.mantle.gamma_multiply(0.6)).corner_radius(10).inner_margin(PAD).show(ui, |ui| {
        ui.set_width(LIST_W - 2.0 * PAD);
        match &mut app.new_list {
            None => {
                if ui.add(egui::Button::new(RichText::new("+  Add another list").color(pal.subtext0)).frame(false)).clicked() {
                    app.new_list = Some(String::new());
                }
            }
            Some(name) => {
                let r = ui.add(egui::TextEdit::singleline(name).hint_text("List name…").desired_width(f32::INFINITY));
                r.request_focus();
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let mut add = enter;
                ui.horizontal(|ui| {
                    add |= ui.add(egui::Button::new(RichText::new("Add list").color(pal.on_accent)).fill(pal.mauve)).clicked();
                    if ui.button("✕").clicked() {
                        app.new_list = None;
                    }
                });
                if add {
                    let name = app.new_list.take().unwrap_or_default();
                    if !name.trim().is_empty() {
                        let id = app.store.boards.new_id();
                        if let Some(b) = app.store.boards.board_mut(board) {
                            let done = fold(name.trim()) == "done" || fold(name.trim()) == "kesz";
                            b.lists.push(List { id, name: name.trim().into(), done, cards: Vec::new() });
                        }
                        app.boards_changed(true);
                        app.new_list = Some(String::new());
                    }
                }
            }
        }
    });
}

fn list_menu(app: &mut App, ui: &mut Ui, list: &List) {
    ui.menu_button("⋯", |ui| {
        if ui.button("Add a card").clicked() {
            app.quick_add = Some(list.id);
            app.focus_quick = true;
            ui.close();
        }
        if ui.button("Rename").clicked() {
            app.rename_list = Some((list.id, list.name.clone()));
            ui.close();
        }
        ui.separator();
        let sort = |app: &mut App, by_due: bool| {
            if let Some((b, l)) = app.store.boards.locate_list(list.id) {
                let cards = &mut app.store.boards.boards[b].lists[l].cards;
                if by_due {
                    cards.sort_by_key(|c| (c.due.is_none(), c.due));
                } else {
                    cards.sort_by_cached_key(|c| model::collate_key(&c.title));
                }
                app.boards_changed(true);
            }
        };
        if ui.button("Sort by title (A–Z)").clicked() {
            sort(app, false);
            ui.close();
        }
        if ui.button("Sort by due date").clicked() {
            sort(app, true);
            ui.close();
        }
        let mut done = list.done;
        if ui.checkbox(&mut done, "Cards here are finished").on_hover_text("Finished cards don't show as unfinished in Today").changed() {
            if let Some((b, l)) = app.store.boards.locate_list(list.id) {
                app.store.boards.boards[b].lists[l].done = done;
                app.boards_changed(true);
            }
        }
        ui.separator();
        if ui.button("Archive every card here").clicked() {
            if let Some((b, l)) = app.store.boards.locate_list(list.id) {
                app.store.boards.boards[b].lists[l].cards.iter_mut().for_each(|c| c.archived = true);
                app.boards_changed(true);
            }
            ui.close();
        }
        if ui.button("Delete this list…").clicked() {
            app.confirm = Some((format!("Delete the list \"{}\" and its {} cards?", list.name, list.cards.len()), Confirm::DeleteList(list.id)));
            ui.close();
        }
    });
}

fn card_menu(app: &mut App, ui: &mut Ui, id: Id) {
    let ctx = ui.ctx().clone();
    if ui.button("Open").clicked() {
        app.open_card = Some(id);
        app.card_day = app.today();
        ui.close();
    }
    if ui.button("Create branch (B)").clicked() {
        app.make_branch(&ctx, id);
        ui.close();
    }
    if ui.button("Archive (C)").clicked() {
        if let Some(c) = app.store.boards.card_mut(id) {
            c.archived = true;
            app.boards_changed(true);
        }
        ui.close();
    }
    let lists: Vec<(Id, String)> = app.board_ref().lists.iter().map(|l| (l.id, l.name.clone())).collect();
    ui.menu_button("Move to", |ui| {
        for (l, n) in lists {
            if ui.button(n).clicked() {
                app.store.boards.move_card(id, l, None);
                app.boards_changed(true);
                ui.close();
            }
        }
    });
}

pub fn archive(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Archived cards").strong());
        if ui.small_button("✕").clicked() {
            app.show_archive = false;
        }
    });
    ui.add_space(6.0);
    let board = app.board_ref().clone();
    let words = search_words(&app.search);
    let mut any = false;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for l in &board.lists {
            for c in l.cards.iter().filter(|c| c.archived) {
                let mut probe = c.clone();
                probe.archived = false;
                if !visible(&probe, &board.labels, &words, &[]) {
                    continue;
                }
                any = true;
                egui::Frame::new().fill(pal.surface0).corner_radius(8).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(&c.title);
                    ui.label(RichText::new(format!("in {}", l.name)).size(12.0).color(pal.subtext0));
                    ui.horizontal(|ui| {
                        if ui.small_button("Restore").clicked() {
                            if let Some(x) = app.store.boards.card_mut(c.id) {
                                x.archived = false;
                                app.boards_changed(true);
                            }
                        }
                        if ui.small_button("Open").clicked() {
                            app.open_card = Some(c.id);
                        }
                        if ui.small_button("Delete…").clicked() {
                            app.confirm = Some((format!("Delete \"{}\" for good?", c.title), Confirm::DeleteCard(c.id)));
                        }
                    });
                });
                ui.add_space(4.0);
            }
        }
        if !any {
            ui.label(RichText::new("Nothing archived on this board.").color(pal.subtext0));
        }
    });
}

/// The card's window: title, labels, due date, description, checklist, and
/// its day log for a chosen day.
pub fn card_modal(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.open_card else { return };
    let Some(before) = app.store.boards.card(id).cloned() else {
        app.open_card = None;
        return;
    };
    let pal = app.pal;
    let (bi, li, _) = app.store.boards.locate(id).unwrap();
    let board = app.store.boards.boards[bi].clone();
    let list_name = board.lists[li].name.clone();
    let mut c = before.clone();
    let mut structural = false;
    let mut close = false;
    let today = app.today();
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::B)) {
        app.make_branch(ctx, id);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A)) {
        c.archived = !c.archived;
        structural = true;
    }
    let screen = ctx.content_rect();
    let resp = egui::Modal::new(egui::Id::unique("card")).frame(egui::Frame::popup(&ctx.global_style()).fill(pal.mantle).inner_margin(18)).show(ctx, |ui| {
        ui.set_width((screen.width() - 80.0).min(900.0));
        egui::ScrollArea::vertical().max_height(screen.height() - 90.0).min_scrolled_height((screen.height() - 120.0).min(900.0)).show(ui, |ui| {
            if c.archived {
                egui::Frame::new().fill(pal.yellow.gamma_multiply(0.25)).corner_radius(6).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label("This card is archived.");
                });
                ui.add_space(6.0);
            }
            ui.add(egui::TextEdit::singleline(&mut c.title).font(FontId::proportional(21.0)).desired_width(f32::INFINITY).frame(egui::Frame::NONE));
            ui.label(RichText::new(format!("in list {list_name} · {}", board.name)).color(pal.subtext0));
            ui.add_space(10.0);
            let side = 200.0;
            ui.horizontal_top(|ui| {
                let main_w = ui.available_width() - side - 16.0;
                ui.vertical(|ui| {
                    ui.set_width(main_w);
                    card_main(app, ui, &pal, &mut c, &board, &mut structural, today);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(side);
                    card_side(app, ui, &pal, &mut c, &board, &mut structural, &mut close, today);
                });
            });
        });
    });
    if resp.should_close() {
        close = true;
    }
    if c != before {
        if let Some(x) = app.store.boards.card_mut(id) {
            *x = c;
        }
        app.boards_changed(structural);
    }
    if close {
        app.open_card = None;
    }
}

fn section(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).strong().size(15.0).color(pal.text));
    ui.add_space(2.0);
}

fn card_main(app: &mut App, ui: &mut Ui, pal: &Palette, c: &mut Card, board: &model::Board, structural: &mut bool, today: NaiveDate) {
    // Labels.
    ui.horizontal_wrapped(|ui| {
        for l in board.labels.iter().filter(|l| c.labels.contains(&l.id)) {
            let col = label_color(pal, l.color);
            ui.add(egui::Button::new(RichText::new(&l.name).color(crate::theme::contrasting(col)).size(12.5)).fill(col).corner_radius(4)).on_hover_text("Labels are changed on the right");
        }
        if let Some(d) = c.due {
            ui.label(RichText::new(format!("🕑 Due {}", d.format("%Y-%m-%d"))).color(if d < today { pal.red } else { pal.subtext1 }));
        }
    });
    section(ui, pal, "Description");
    ui.add(egui::TextEdit::multiline(&mut c.desc).hint_text("Add a more detailed description…").desired_rows(3).desired_width(f32::INFINITY));

    // Checklist.
    let (done, all) = c.progress();
    section(ui, pal, &format!("Checklist  {done}/{all}"));
    if all > 0 {
        ui.add(egui::ProgressBar::new(done as f32 / all as f32).desired_height(8.0).fill(if done == all { pal.green } else { pal.mauve }));
    }
    let mut remove = None;
    for (i, item) in c.checklist.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui.checkbox(&mut item.done, "").changed() {
                *structural = true;
            }
            ui.add(egui::TextEdit::singleline(&mut item.text).desired_width(ui.available_width() - 30.0).frame(egui::Frame::NONE));
            if ui.small_button("✕").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        c.checklist.remove(i);
        *structural = true;
    }
    let r = ui.add(egui::TextEdit::singleline(&mut app.checklist_text).hint_text("+ Add an item (Enter)").desired_width(f32::INFINITY));
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !app.checklist_text.trim().is_empty() {
        c.checklist.push(model::Check { text: app.checklist_text.trim().into(), done: false });
        app.checklist_text.clear();
        *structural = true;
        r.request_focus();
    }
}

#[allow(clippy::too_many_arguments)]
fn card_side(app: &mut App, ui: &mut Ui, pal: &Palette, c: &mut Card, board: &model::Board, structural: &mut bool, close: &mut bool, today: NaiveDate) {
    let ctx = ui.ctx().clone();
    let full = vec2(ui.available_width(), 28.0);
    ui.label(RichText::new("Labels").size(12.0).color(pal.subtext0));
    let mut labels = board.labels.clone();
    let mut labels_changed = false;
    for (n, l) in labels.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let mut on = c.labels.contains(&l.id);
            let col = label_color(pal, l.color);
            if ui.checkbox(&mut on, "").on_hover_text(format!("Key {} over a card", n + 1)).changed() {
                if on {
                    c.labels.push(l.id);
                } else {
                    c.labels.retain(|x| *x != l.id);
                }
                *structural = true;
            }
            let r = ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(96.0).background_color(col.gamma_multiply(0.35)));
            labels_changed |= r.changed();
            ui.menu_button(RichText::new("●").color(col), |ui| {
                for (i, name) in LABEL_NAMES.iter().enumerate() {
                    if ui.button(RichText::new(format!("● {name}")).color(label_color(pal, i as u8))).clicked() {
                        l.color = i as u8;
                        labels_changed = true;
                        ui.close();
                    }
                }
            });
        });
    }
    if ui.small_button("+ New label").clicked() {
        let id = app.store.boards.new_id();
        labels.push(Label { id, name: "New".into(), color: (labels.len() % 8) as u8 });
        labels_changed = true;
    }
    if labels_changed {
        if let Some(b) = app.store.boards.board_mut(board.id) {
            b.labels = labels;
        }
        app.boards_changed(false);
    }

    ui.add_space(10.0);
    ui.label(RichText::new("Due date").size(12.0).color(pal.subtext0));
    let id = egui::Id::unique(("due", c.id));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| c.due.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default());
    let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("YYYY-MM-DD").desired_width(f32::INFINITY));
    if r.changed() {
        if let Ok(d) = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d") {
            c.due = Some(d);
        } else if text.trim().is_empty() {
            c.due = None;
        }
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    ui.horizontal(|ui| {
        if ui.small_button("Today").clicked() {
            c.due = Some(today);
            *structural = true;
        }
        if ui.small_button("+1 day").clicked() {
            c.due = Some(c.due.unwrap_or(today) + Days::days(1));
            *structural = true;
        }
        if ui.small_button("+1 week").clicked() {
            c.due = Some(c.due.unwrap_or(today) + Days::days(7));
            *structural = true;
        }
        if c.due.is_some() && ui.small_button("✕").clicked() {
            c.due = None;
            *structural = true;
        }
    });

    ui.add_space(10.0);
    ui.label(RichText::new("Actions").size(12.0).color(pal.subtext0));
    let branch = model::branch_name(today, &app.store.settings.user, &c.title);
    if ui.add(egui::Button::new("🌿 Create branch").min_size(full)).on_hover_text(format!("Copies {branch} (Ctrl+Shift+B)")).clicked() {
        app.make_branch(&ctx, c.id);
    }
    ui.label(RichText::new(&branch).size(11.0).monospace().color(pal.overlay1));
    let lists: Vec<(Id, String)> = board.lists.iter().map(|l| (l.id, l.name.clone())).collect();
    let here = app.store.boards.list_of(c.id).map(|l| l.id);
    egui::ComboBox::from_id_salt("move-to").selected_text("Move to list…").width(ui.available_width() - 8.0).show_ui(ui, |ui| {
        for (l, n) in lists {
            if ui.selectable_label(Some(l) == here, n).clicked() && Some(l) != here {
                app.store.boards.move_card(c.id, l, None);
                app.boards_changed(true);
            }
        }
    });
    let arch = if c.archived { "↺ Restore" } else { "🗄 Archive" };
    if ui.add(egui::Button::new(arch).min_size(full)).on_hover_text("Ctrl+Shift+A").clicked() {
        c.archived = !c.archived;
        *structural = true;
    }
    if ui.add(egui::Button::new(RichText::new("🗑 Delete…").color(pal.red)).min_size(full)).clicked() {
        app.confirm = Some((format!("Delete \"{}\" for good?", c.title), Confirm::DeleteCard(c.id)));
    }
    ui.add_space(10.0);
    if ui.add(egui::Button::new(RichText::new("Close").color(pal.on_accent)).fill(pal.mauve).min_size(full)).on_hover_text("Esc").clicked() {
        *close = true;
    }
}
