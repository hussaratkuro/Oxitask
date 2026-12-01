//! The day log: a nested outline per card and day (Enter, Tab, Shift+Tab,
//! Alt+Up/Down, drag by the handle), the Today and Week views, snippets and
//! the report preview.

use crate::app::{App, View};
use crate::model::{self, Id, Line, MAX_DEPTH};
use crate::report;
use crate::theme::Palette;
use chrono::{Datelike, Duration as Days, NaiveDate};
use eframe::egui::{self, Key, Modifiers, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use egui::text::{CCursor, CCursorRange};

const INDENT: f32 = 24.0;
const HANDLE: f32 = 14.0;

#[derive(Default)]
pub struct EditState {
    /// A line to focus next frame, with the cursor at this character.
    pub focus: Option<(Id, usize)>,
    /// The line last typed in, where snippets go.
    pub last_focus: Option<(u64, Id)>,
    /// A line being dragged by its handle.
    pub drag: Option<(u64, Id)>,
    /// A dropped line that leaves its block: (from, line, into, before, depth).
    pub pending: Option<(u64, Id, u64, usize, u8)>,
    /// Where each line's drag handle was drawn (for the self-test).
    pub handles: std::collections::HashMap<Id, Rect>,
}

/// Identifies one block's editor (a card's on a day, or a loose block).
pub fn owner(day: NaiveDate, card: Option<Id>, block: usize) -> u64 {
    egui::Id::unique(("block", day, card, if card.is_some() { 0 } else { block })).value()
}

pub fn day_name(d: NaiveDate, today: NaiveDate) -> String {
    let rel = match (today - d).num_days() {
        0 => "Today · ",
        1 => "Yesterday · ",
        -1 => "Tomorrow · ",
        _ => "",
    };
    format!("{rel}{} {}", d.format("%A"), d.format("%m.%d"))
}

enum Act {
    Indent(usize),
    Outdent(usize),
    Up(usize),
    Down(usize),
    FocusPrev(usize, usize),
    FocusNext(usize, usize),
    Split(usize, usize),
    Join(usize),
}

/// Draws and edits an outline. Returns (text changed, structure changed).
pub fn outline(ui: &mut Ui, pal: &Palette, owner: u64, lines: &mut Vec<Line>, next_id: &mut Id, st: &mut EditState) -> (bool, bool) {
    let ctx = ui.ctx().clone();
    let mut text = false;
    let mut act = None;
    let mut rows: Vec<Rect> = Vec::new();
    let left = ui.cursor().left();
    ui.spacing_mut().item_spacing.y = 2.0;
    // Empty lines don't stay: one goes when you leave it, and any left from
    // before goes while you aren't typing in this message.
    let mut left_empty: Vec<Id> = Vec::new();
    let typing_here = lines.iter().any(|l| st.focus.is_some_and(|(f, _)| f == l.id) || ctx.memory(|m| m.has_focus(egui::Id::unique(("line", l.id)))));
    if !typing_here && st.drag.is_none() && lines.iter().any(|l| l.text.trim().is_empty()) {
        drop_empty(lines, |_| true);
        return (true, false);
    }
    for i in 0..lines.len() {
        let lid = lines[i].id;
        let id = egui::Id::unique(("line", lid));
        if st.focus.is_some_and(|(f, _)| f == lid) {
            let (_, at) = st.focus.take().unwrap();
            let at = at.min(lines[i].text.chars().count());
            let mut s = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
            s.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
            s.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if ctx.memory(|m| m.has_focus(id)) && act.is_none() {
            st.last_focus = Some((owner, lid));
            let range = egui::TextEdit::load_state(&ctx, id).and_then(|s| s.cursor.char_range());
            let cur = range.map(|r| r.primary.index.0).unwrap_or(0);
            let empty_sel = range.is_none_or(|r| r.primary == r.secondary);
            let take = |m: Modifiers, k: Key| ui.input_mut(|inp| inp.consume_key(m, k));
            act = if take(Modifiers::SHIFT, Key::Tab) {
                Some(Act::Outdent(i))
            } else if take(Modifiers::NONE, Key::Tab) {
                Some(Act::Indent(i))
            } else if take(Modifiers::ALT, Key::ArrowUp) {
                Some(Act::Up(i))
            } else if take(Modifiers::ALT, Key::ArrowDown) {
                Some(Act::Down(i))
            } else if take(Modifiers::NONE, Key::ArrowUp) {
                Some(Act::FocusPrev(i, cur))
            } else if take(Modifiers::NONE, Key::ArrowDown) {
                Some(Act::FocusNext(i, cur))
            } else if take(Modifiers::NONE, Key::Enter) {
                Some(Act::Split(i, cur))
            } else if cur == 0 && empty_sel && take(Modifiers::NONE, Key::Backspace) {
                Some(Act::Join(i))
            } else {
                None
            };
        }
        let depth = lines[i].depth as f32;
        let r = ui.horizontal(|ui| {
            let (h, hr) = ui.allocate_exact_size(vec2(HANDLE, 22.0), Sense::drag());
            let dots = if hr.hovered() || st.drag == Some((owner, lid)) { pal.subtext1 } else { pal.surface2 };
            for k in 0..6 {
                let c = pos2(h.left() + 4.0 + (k % 2) as f32 * 5.0, h.center().y - 5.0 + (k / 2) as f32 * 5.0);
                ui.painter().circle_filled(c, 1.3, dots);
            }
            if hr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            st.handles.insert(lid, h);
            if hr.drag_started() {
                st.drag = Some((owner, lid));
            }
            ui.add_space(depth * INDENT);
            let bullet = ["•", "◦", "▪", "‣", "•", "◦", "▪", "‣"][lines[i].depth.min(MAX_DEPTH) as usize];
            ui.label(RichText::new(bullet).color(pal.mauve));
            let focused = ctx.memory(|m| m.has_focus(id));
            let te = egui::TextEdit::singleline(&mut lines[i].text)
                .id(id)
                .lock_focus(true)
                .font(egui::FontId::proportional(if depth == 0.0 { 15.5 } else { 14.0 }))
                .hint_text(if focused { "Type what you did…" } else { "" })
                .desired_width(f32::INFINITY)
                .frame(if focused { egui::Frame::new().fill(pal.crust).corner_radius(4).inner_margin(egui::Margin::symmetric(4, 2)) } else { egui::Frame::NONE.inner_margin(egui::Margin::symmetric(4, 2)) });
            let r = ui.add(te);
            if r.changed() {
                text = true;
            }
            if r.lost_focus() && lines[i].text.trim().is_empty() {
                left_empty.push(lid);
            }
        });
        rows.push(r.response.rect);
    }

    // Dropping a dragged line (from here or another block): the row under the
    // pointer, the level from how far right.
    if let (Some((o, lid)), Some(p), Some(first), Some(last)) = (st.drag, ctx.pointer_latest_pos(), rows.first(), rows.last()) {
        let area = Rect::from_min_max(pos2(left, first.top() - 10.0), pos2(last.right(), last.bottom() + 14.0));
        if area.contains(p) {
            let to = rows.iter().position(|r| r.center().y > p.y).unwrap_or(lines.len());
            let base = left + HANDLE + 8.0;
            let depth = ((p.x - base) / INDENT).round().clamp(0.0, MAX_DEPTH as f32) as u8;
            let max = if to == 0 { 0 } else { lines[to - 1].depth + 1 };
            let shown = depth.min(max);
            let y = rows.get(to).map(|r| r.top()).unwrap_or(last.bottom());
            let x = base + shown as f32 * INDENT;
            ui.painter().line_segment([pos2(x, y), pos2(x + 260.0, y)], Stroke::new(2.0, pal.mauve));
            ui.painter().circle_filled(pos2(x, y), 3.5, pal.mauve);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            if ctx.input(|i| i.pointer.any_released() || !i.pointer.primary_down()) {
                st.drag = None;
                if o != owner {
                    st.pending = Some((o, lid, owner, to, depth));
                    return (text, false);
                }
                if let Some(from) = lines.iter().position(|l| l.id == lid) {
                    let before: Vec<(u8, Id)> = lines.iter().map(|l| (l.depth, l.id)).collect();
                    model::move_to(lines, from, to, depth);
                    let after: Vec<(u8, Id)> = lines.iter().map(|l| (l.depth, l.id)).collect();
                    return (text, before != after);
                }
            }
        }
    }

    let structure = match act {
        None => false,
        Some(Act::Indent(i)) => model::indent(lines, i),
        Some(Act::Outdent(i)) => model::outdent(lines, i),
        Some(Act::Up(i)) => model::move_up(lines, i),
        Some(Act::Down(i)) => model::move_down(lines, i),
        Some(Act::FocusPrev(i, c)) => {
            if i > 0 {
                st.focus = Some((lines[i - 1].id, c));
            }
            false
        }
        Some(Act::FocusNext(i, c)) => {
            if let Some(l) = lines.get(i + 1) {
                st.focus = Some((l.id, c));
            }
            false
        }
        Some(Act::Split(i, c)) => {
            let at = lines[i].text.char_indices().nth(c).map(|(b, _)| b).unwrap_or(lines[i].text.len());
            let tail = lines[i].text.split_off(at);
            let tail = tail.trim_start().to_string();
            let d = lines[i].depth;
            let has_kids = lines.get(i + 1).is_some_and(|l| l.depth > d);
            let id = *next_id;
            *next_id += 1;
            let depth = if has_kids && tail.is_empty() { (d + 1).min(MAX_DEPTH) } else { d };
            lines.insert(i + 1, Line { id, depth, text: tail });
            st.focus = Some((id, 0));
            true
        }
        Some(Act::Join(i)) => {
            if i == 0 {
                if lines[0].text.is_empty() && (lines.len() == 1 || lines[1].depth == 0) {
                    lines.remove(0);
                    if let Some(l) = lines.first() {
                        st.focus = Some((l.id, 0));
                    }
                    true
                } else {
                    false
                }
            } else {
                let tail = lines.remove(i).text;
                let prev = &mut lines[i - 1];
                st.focus = Some((prev.id, prev.text.chars().count()));
                prev.text.push_str(&tail);
                model::normalize(lines);
                true
            }
        }
    };
    if !left_empty.is_empty() {
        let keep = st.focus.map(|(f, _)| f);
        drop_empty(lines, |id| left_empty.contains(&id) && Some(id) != keep);
        return (true, structure);
    }
    (text, structure)
}

/// Removes the empty lines `pick` chooses; what was under them moves up.
fn drop_empty(lines: &mut Vec<Line>, pick: impl Fn(Id) -> bool) {
    lines.retain(|l| !(l.text.trim().is_empty() && pick(l.id)));
    model::normalize(lines);
}

/// The outline of one block of a day, saved as it changes.
pub fn block_outline(app: &mut App, ui: &mut Ui, day: NaiveDate, bi: usize, owner: u64) {
    let pal = app.pal;
    let model::Log { next_id, days } = &mut app.store.log;
    let Some(block) = days.get_mut(&day).and_then(|b| b.get_mut(bi)) else { return };
    let (t, s) = outline(ui, &pal, owner, &mut block.lines, next_id, &mut app.edit);
    if t || s {
        app.log_changed(s);
    }
}

/// Snippet buttons: the line goes after the line last typed in (if it is in
/// this block), else at the end.
pub fn snippet_bar(app: &mut App, ui: &mut Ui, day: NaiveDate, card: Option<Id>, owner: u64) {
    let pal = app.pal;
    let snippets = app.store.settings.snippets.clone();
    if snippets.iter().all(|s| s.trim().is_empty()) {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Snippets:").size(12.0).color(pal.subtext0));
        for s in snippets.iter().filter(|s| !s.trim().is_empty()) {
            if ui.add(egui::Button::new(RichText::new(s).size(12.5)).fill(pal.surface0).corner_radius(10)).on_hover_text("Adds this line").clicked() {
                insert_line(app, day, card, owner, s);
            }
        }
    });
}

fn insert_line(app: &mut App, day: NaiveDate, card: Option<Id>, owner_key: u64, text: &str) {
    let blocks = app.store.log.days.get(&day);
    let target = app.edit.last_focus.filter(|(o, _)| *o == owner_key).and_then(|(_, lid)| {
        let blocks = blocks?;
        blocks.iter().enumerate().find_map(|(bi, b)| b.lines.iter().position(|l| l.id == lid).map(|li| (bi, li)))
    });
    let lid = match target {
        Some((bi, li)) => {
            let id = app.store.log.new_id();
            let lines = &mut app.store.log.days.get_mut(&day).unwrap()[bi].lines;
            if lines[li].text.trim().is_empty() {
                lines[li].text = text.to_string();
                lines[li].id
            } else {
                let depth = lines[li].depth;
                let at = model::subtree_end(lines, li);
                lines.insert(at, Line { id, depth, text: text.to_string() });
                id
            }
        }
        None => {
            let id = app.log_line(day, card, text);
            if card.is_none() {
                // A loose snippet joins the loose block this editor belongs to.
                return finish_insert(app, id);
            }
            id
        }
    };
    finish_insert(app, lid);
}

fn finish_insert(app: &mut App, lid: Id) {
    app.edit.focus = Some((lid, usize::MAX));
    app.log_changed(true);
}

/// Messages: the day's end-of-day message, written as an outline of topics
/// with their details under them. Kept apart from the board.
pub fn today_view(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let today = app.today();
    let day = app.day;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 12)).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("◀").on_hover_text("Day before (Alt+Left)").clicked() || ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
                app.day -= Days::days(1);
            }
            ui.label(RichText::new(day_name(day, today)).size(20.0).strong());
            if ui.button("▶").on_hover_text("Day after (Alt+Right)").clicked() || ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowRight)) {
                app.day += Days::days(1);
            }
            if day != today && ui.button("Back to today").clicked() {
                app.day = today;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = egui::Button::new(RichText::new(format!("📋 Copy the message for {}", day.format("%m.%d"))).color(pal.on_accent)).fill(pal.mauve);
                if ui.add(b).on_hover_text("Ctrl+R").clicked() {
                    app.report_now(&ctx, day);
                }
            });
        });
        ui.add_space(8.0);
        let w = ui.available_width().min(960.0);
        ui.vertical(|ui| {
            ui.set_width(w);
            egui::ScrollArea::vertical().id_salt("messages").auto_shrink([false, false]).show(ui, |ui| messages(app, ui, &pal, day));
        });
    });
}

/// A new topic with an empty line under it, ready for its details.
pub fn new_topic(app: &mut App, day: NaiveDate, title: &str) -> Id {
    let (bi, _) = app.store.log.add_line(day, None, title);
    let id = app.store.log.new_id();
    app.store.log.days.get_mut(&day).unwrap()[bi].lines.push(Line { id, depth: 1, text: String::new() });
    app.log_changed(true);
    id
}

fn messages(app: &mut App, ui: &mut Ui, pal: &Palette, day: NaiveDate) {
    let n = app.store.log.day(day).len();
    if n == 0 {
        ui.label(RichText::new("Nothing written for this day yet. Type a topic below and press Enter, then write its details under it.").color(pal.subtext0));
        ui.add_space(8.0);
    }
    let mut swap = None;
    for bi in 0..n {
        let b = &app.store.log.day(day)[bi];
        let card = b.card;
        let title = app.store.block_title(b);
        let owner = owner(day, card, bi);
        egui::Frame::new().fill(pal.mantle).corner_radius(10).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Older days may still hold lines written on a card.
            if card.is_some() || n > 1 {
                ui.horizontal(|ui| {
                    if card.is_some() {
                        ui.label(RichText::new(&title).strong().size(15.5).color(pal.text)).on_hover_text("Written on a card in an earlier version; it is a topic in the message");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(bi + 1 < n, egui::Button::new("⬇").small()).on_hover_text("Later in the message").clicked() {
                            swap = Some((bi, bi + 1));
                        }
                        if ui.add_enabled(bi > 0, egui::Button::new("⬆").small()).on_hover_text("Earlier in the message").clicked() {
                            swap = Some((bi - 1, bi));
                        }
                    });
                });
            }
            block_outline(app, ui, day, bi, owner);
            if ui.add(egui::Button::new(RichText::new("+ line").size(12.0).color(pal.subtext0)).frame(false)).clicked() {
                let id = app.store.log.new_id();
                if let Some(b) = app.store.log.days.get_mut(&day).and_then(|b| b.get_mut(bi)) {
                    let depth = b.lines.last().map(|l| l.depth.max(1)).unwrap_or(0);
                    b.lines.push(Line { id, depth, text: String::new() });
                }
                app.edit.focus = Some((id, 0));
                app.log_changed(true);
            }
        });
        ui.add_space(8.0);
    }
    if let Some((from, line, into, to, depth)) = app.edit.pending.take() {
        let index = |o: u64| app.store.log.day(day).iter().enumerate().position(|(bi, b)| owner(day, b.card, bi) == o);
        if let (Some(f), Some(i)) = (index(from), index(into))
            && app.store.log.move_between(day, f, line, i, to, depth)
        {
            app.log_changed(true);
        }
    }
    if let Some((a, b)) = swap
        && let Some(v) = app.store.log.days.get_mut(&day)
    {
        v.swap(a, b);
        app.log_changed(true);
    }

    // A new topic.
    egui::Frame::new().fill(pal.surface0.gamma_multiply(0.5)).corner_radius(10).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let r = ui.add(egui::TextEdit::singleline(&mut app.loose_text).hint_text("New topic, e.g. \"Ikon méret állítás\", then Enter   — Ctrl+L").desired_width(f32::INFINITY));
        if std::mem::take(&mut app.focus_loose) {
            r.request_focus();
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let t = app.loose_text.trim().to_string();
            if t.is_empty() {
                r.request_focus();
            } else {
                let child = new_topic(app, day, &t);
                app.loose_text.clear();
                app.edit.focus = Some((child, 0));
            }
        }
        let loose_owner = app.store.log.day(day).iter().rposition(|b| b.card.is_none()).map(|bi| owner(day, None, bi)).unwrap_or(0);
        snippet_bar(app, ui, day, None, loose_owner);
        ui.add_space(2.0);
        ui.label(
            RichText::new("Enter: new line · Tab / Shift+Tab: put under the line above / back out · Alt+↑↓: move · drag the dots to move · a line with lines under it gets a colon")
                .size(11.5)
                .color(pal.overlay1),
        );
    });
}

/// The reports of the last days, ready to copy.
pub fn week_view(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let ctx = ui.ctx().clone();
    let today = app.today();
    let days: Vec<NaiveDate> = (0..7).map(|k| today - Days::days(k)).collect();
    let reports: Vec<(NaiveDate, String)> = days.iter().filter(|d| !app.store.log.day(**d).is_empty()).map(|d| (*d, report::for_day(&app.store, *d))).collect();
    egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 12)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("The last 7 days").size(20.0).strong());
            if !reports.is_empty() && ui.button("📋 Copy all").clicked() {
                let all = reports.iter().rev().map(|(_, r)| r.as_str()).collect::<Vec<_>>().join("\n");
                app.copy(&ctx, all, "every report of the week");
            }
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if reports.is_empty() {
                ui.label(RichText::new("Nothing logged in the last 7 days.").color(pal.subtext0));
            }
            for (d, r) in reports {
                egui::Frame::new().fill(pal.mantle).corner_radius(10).inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let wd = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][d.weekday().num_days_from_monday() as usize];
                        ui.label(RichText::new(format!("{wd} {}", d.format("%m.%d"))).strong().size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("📋 Copy").clicked() {
                                app.copy(&ctx, r.clone(), &format!("the report for {}", d.format("%m.%d")));
                            }
                            if ui.button("Edit…").clicked() {
                                app.open_report(d);
                            }
                            if ui.button("Open day").clicked() {
                                app.view = View::Today;
                                app.day = d;
                            }
                        });
                    });
                    ui.add(egui::Label::new(RichText::new(&r).monospace().size(13.0).color(pal.subtext1)).selectable(true));
                });
                ui.add_space(8.0);
            }
        });
    });
}

/// The editable preview: rebuilt for any day, copied as plain text.
pub fn report_modal(app: &mut App, ctx: &egui::Context) {
    if app.report.is_none() {
        return;
    }
    let pal = app.pal;
    let today = app.today();
    let mut close = false;
    let mut copy = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let mut rebuild_day = None;
    let screen = ctx.content_rect();
    let resp = egui::Modal::new(egui::Id::unique("report")).frame(egui::Frame::popup(&ctx.global_style()).fill(pal.mantle).inner_margin(18)).show(ctx, |ui| {
        let rep = app.report.as_mut().unwrap();
        ui.set_width((screen.width() - 120.0).min(760.0));
        ui.horizontal(|ui| {
            ui.label(RichText::new("End-of-day report").size(19.0).strong());
            ui.add_space(10.0);
            if ui.button("◀").on_hover_text("Day before").clicked() {
                rebuild_day = Some(rep.day - Days::days(1));
            }
            ui.label(RichText::new(day_name(rep.day, today)).color(pal.mauve));
            if ui.button("▶").on_hover_text("Day after").clicked() {
                rebuild_day = Some(rep.day + Days::days(1));
            }
            if rep.day != today && ui.button("Today").clicked() {
                rebuild_day = Some(today);
            }
        });
        ui.label(RichText::new("Edit freely before copying; edits here don't change the log.").size(12.0).color(pal.subtext0));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(screen.height() - 240.0).show(ui, |ui| {
            ui.add(egui::TextEdit::multiline(&mut rep.text).font(egui::TextStyle::Monospace).desired_rows(16).desired_width(f32::INFINITY).lock_focus(true));
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new("📋 Copy to clipboard").strong().color(pal.on_accent)).fill(pal.mauve)).on_hover_text("Ctrl+Enter").clicked() {
                copy = true;
            }
            if ui.button("↻ Rebuild from the log").clicked() {
                rebuild_day = Some(rep.day);
            }
            if ui.button("Close").on_hover_text("Esc").clicked() {
                close = true;
            }
        });
    });
    if let Some(d) = rebuild_day {
        app.open_report(d);
    }
    if copy && let Some(rep) = &app.report {
        let (text, day) = (report::tidy(&rep.text), rep.day);
        app.copy(ctx, text, &format!("the report for {}", day.format("%m.%d")));
    }
    if close || resp.should_close() {
        app.report = None;
    }
}
