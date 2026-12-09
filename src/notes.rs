//! Notes: free-form meeting notes with typed text and a drawing area you can
//! write in with a mouse, a touch screen or a stylus (pen pressure is used
//! when the system passes it on).

use crate::app::{App, Confirm};
use crate::model::{Id, Ink};
use crate::theme::Palette;
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Pen,
    Eraser,
}

pub struct NoteState {
    pub open: Option<Id>,
    pub search: String,
    pub tool: Tool,
    pub color: u8,
    pub width: f32,
    /// The stroke being drawn right now.
    pub stroke: Option<Vec<[f32; 3]>>,
    /// Where the drawing area was last frame (for the self-test).
    pub canvas: Option<egui::Rect>,
    pub focus_title: bool,
}

impl Default for NoteState {
    fn default() -> Self {
        NoteState { open: None, search: String::new(), tool: Tool::Pen, color: 0, width: 2.5, stroke: None, canvas: None, focus_title: false }
    }
}

const INK: usize = 6;

pub fn ink_color(pal: &Palette, i: u8) -> Color32 {
    [pal.text, pal.red, pal.blue, pal.green, pal.yellow, pal.mauve][i as usize % INK]
}

/// A new note named after the moment it was made, opened with its title selected.
pub fn new_note(app: &mut App) -> Id {
    let now = chrono::Local::now().naive_local();
    let id = app.store.notes.add(&format!("Meeting {}", now.format("%m.%d %a %H:%M")), now);
    app.notes_ui.open = Some(id);
    app.notes_ui.focus_title = true;
    app.notes_changed(true);
    id
}

pub fn notes_view(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    if app.notes_ui.open.is_none_or(|id| app.store.notes.get(id).is_none()) {
        app.notes_ui.open = app.store.notes.notes.first().map(|n| n.id);
    }
    egui::Panel::left("notes-list").default_size(260.0).resizable(true).frame(egui::Frame::NONE.fill(pal.mantle).inner_margin(10)).show(ui, |ui| list(app, ui, &pal));
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.base).inner_margin(egui::Margin::symmetric(20, 12))).show(ui, |ui| match app.notes_ui.open {
        Some(id) => editor(app, ui, &pal, id),
        None => {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No notes yet").size(18.0).color(pal.subtext0));
                if ui.button("➕ New note").clicked() {
                    new_note(app);
                }
            });
        }
    });
}

fn list(app: &mut App, ui: &mut Ui, pal: &Palette) {
    let b = egui::Button::new(RichText::new("➕ New note").strong().color(pal.on_accent)).fill(pal.mauve);
    if ui.add_sized([ui.available_width(), 28.0], b).on_hover_text("Ctrl+M").clicked() {
        new_note(app);
    }
    ui.add_space(4.0);
    ui.add(egui::TextEdit::singleline(&mut app.notes_ui.search).hint_text("🔍 Search notes").desired_width(f32::INFINITY));
    ui.add_space(4.0);
    let found: Vec<(Id, String, String)> = app.store.notes.find(&app.notes_ui.search).iter().map(|n| (n.id, n.title.clone(), n.created.format("%Y.%m.%d %a %H:%M").to_string())).collect();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (id, title, when) in found {
            let on = app.notes_ui.open == Some(id);
            let title = if title.trim().is_empty() { "(untitled)".to_string() } else { title };
            let r = egui::Frame::new().fill(if on { pal.surface1 } else { pal.surface0 }).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).strong().color(pal.text));
                ui.label(RichText::new(when).size(11.5).color(pal.subtext0));
            });
            if r.response.interact(Sense::click()).clicked() {
                app.notes_ui.open = Some(id);
                app.notes_ui.stroke = None;
            }
            ui.add_space(4.0);
        }
    });
}

fn editor(app: &mut App, ui: &mut Ui, pal: &Palette, id: Id) {
    let ctx = ui.ctx().clone();
    let Some(note) = app.store.notes.get(id) else { return };
    let created = note.created.format("%Y.%m.%d %A %H:%M").to_string();
    let (mut title, mut text, mut height) = (note.title.clone(), note.text.clone(), note.height);
    let mut changed = false;
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut title).font(egui::FontId::proportional(20.0)).hint_text("Title").desired_width(ui.available_width() - 200.0));
        if std::mem::take(&mut app.notes_ui.focus_title) {
            r.request_focus();
            if let Some(mut s) = egui::TextEdit::load_state(&ctx, r.id) {
                s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(title.chars().count()))));
                s.store(&ctx, r.id);
            }
        }
        changed |= r.changed();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("🗑").on_hover_text("Delete this note").clicked() {
                app.confirm = Some((format!("Delete the note \"{title}\"?"), Confirm::DeleteNote(id)));
            }
            if ui.button("📋 Copy text").on_hover_text("Copy the typed text with its title").clicked() {
                app.copy(&ctx, format!("{}\n\n{}", title.trim(), text.trim_end()), "the note");
            }
        });
    });
    ui.label(RichText::new(created).size(12.0).color(pal.subtext0));
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt(("note", id)).auto_shrink([false, false]).show(ui, |ui| {
        let w = ui.available_width().min(1100.0);
        changed |= ui.add(egui::TextEdit::multiline(&mut text).hint_text("Type your notes here…").desired_width(w).desired_rows(8).font(egui::FontId::proportional(15.0))).changed();
        ui.add_space(10.0);
        tools(app, ui, pal, id);
        ui.add_space(4.0);
        let structural = canvas(app, ui, pal, id, vec2(w, height));
        if ui.button("⬇ More room to draw").clicked() {
            height += 300.0;
            changed = true;
        }
        if structural {
            app.notes_changed(true);
        }
    });
    if changed {
        if let Some(n) = app.store.notes.get_mut(id) {
            (n.title, n.text, n.height) = (title, text, height);
        }
        app.notes_changed(false);
    }
}

fn tools(app: &mut App, ui: &mut Ui, pal: &Palette, id: Id) {
    let st = &mut app.notes_ui;
    let mut clear = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Drawing").strong());
        ui.selectable_value(&mut st.tool, Tool::Pen, "🖊 Pen");
        ui.selectable_value(&mut st.tool, Tool::Eraser, "⌫ Eraser").on_hover_text("Rubs out whole strokes");
        ui.add_space(8.0);
        for i in 0..INK as u8 {
            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let sel = st.color == i && st.tool == Tool::Pen;
            ui.painter().circle_filled(r.center(), 8.0, ink_color(pal, i));
            if sel {
                ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(2.0, pal.mauve));
            }
            if resp.clicked() {
                st.color = i;
                st.tool = Tool::Pen;
            }
        }
        ui.add_space(8.0);
        ui.add(egui::Slider::new(&mut st.width, 1.0..=12.0).text("width").max_decimals(1));
        ui.add_space(8.0);
        clear = ui.button("Clear drawing").clicked();
    });
    if clear {
        if let Some(n) = app.store.notes.get_mut(id) {
            if !n.ink.is_empty() {
                n.ink.clear();
                app.notes_changed(true);
                app.say("Drawing cleared (Ctrl+Z brings it back)", true);
            }
        }
    }
}

fn paint(p: &egui::Painter, at: Pos2, color: Color32, width: f32, pts: &[[f32; 3]]) {
    let pt = |q: &[f32; 3]| (at + vec2(q[0], q[1]), (width * q[2].clamp(0.15, 1.0)).max(0.6));
    if let [one] = pts {
        let (c, w) = pt(one);
        p.circle_filled(c, w / 2.0, color);
    }
    // Without pressure: one smooth line.
    if pts.len() > 1 && pts.iter().all(|q| q[2] == pts[0][2]) {
        let w = pt(&pts[0]).1;
        p.add(egui::Shape::line(pts.iter().map(|q| pt(q).0).collect(), Stroke::new(w, color)));
        return;
    }
    for s in pts.windows(2) {
        let ((a, wa), (b, wb)) = (pt(&s[0]), pt(&s[1]));
        let w = (wa + wb) / 2.0;
        p.line_segment([a, b], Stroke::new(w, color));
        // Round joints, so thick strokes don't look broken.
        p.circle_filled(b, w / 2.0, color);
    }
}

/// The drawing area; true when a stroke was finished or rubbed out.
fn canvas(app: &mut App, ui: &mut Ui, pal: &Palette, id: Id, size: egui::Vec2) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::drag());
    app.notes_ui.canvas = Some(rect);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, pal.mantle);
    p.rect_stroke(rect, 8.0, Stroke::new(1.0, pal.surface1), egui::StrokeKind::Inside);
    // Faint ruled lines, like paper.
    let mut y = rect.top() + 32.0;
    while y < rect.bottom() {
        p.hline(rect.x_range().shrink(12.0), y, Stroke::new(1.0, pal.surface0));
        y += 32.0;
    }
    let at = rect.min;
    let Some(note) = app.store.notes.get(id) else { return false };
    for s in &note.ink {
        paint(&p, at, ink_color(pal, s.color), s.width, &s.points);
    }
    let st = &mut app.notes_ui;
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if st.tool == Tool::Pen { egui::CursorIcon::Crosshair } else { egui::CursorIcon::NotAllowed });
    }
    let pressure = ui.input(|i| i.events.iter().rev().find_map(|e| if let egui::Event::Touch { force, .. } = e { *force } else { None })).filter(|f| *f > 0.0).unwrap_or(1.0);
    let here = resp.interact_pointer_pos().map(|q| q - at);
    let mut done = false;
    match st.tool {
        Tool::Pen => {
            if let (true, Some(q)) = (resp.dragged() || resp.drag_started(), here) {
                let pts = st.stroke.get_or_insert_with(Vec::new);
                if pts.last().is_none_or(|l| (vec2(l[0], l[1]) - q).length() >= 0.8) {
                    pts.push([q.x, q.y, pressure]);
                }
            }
            if let Some(pts) = &st.stroke {
                paint(&p, at, ink_color(pal, st.color), st.width, pts);
            }
            let tapped = resp.clicked().then_some(here).flatten();
            if resp.drag_stopped() || tapped.is_some() {
                let mut pts = st.stroke.take().unwrap_or_default();
                if let (true, Some(q)) = (pts.is_empty(), tapped) {
                    pts.push([q.x, q.y, pressure]);
                }
                if !pts.is_empty() {
                    let ink = Ink { color: st.color, width: st.width, points: pts };
                    app.store.notes.get_mut(id).unwrap().ink.push(ink);
                    done = true;
                }
            }
        }
        Tool::Eraser => {
            if let (true, Some(q)) = (resp.dragged() || resp.clicked(), here) {
                let r = 8.0 + st.width;
                p.circle_stroke(at + q, r, Stroke::new(1.0, pal.overlay1));
                let n = app.store.notes.get_mut(id).unwrap();
                let before = n.ink.len();
                n.ink.retain(|s| !s.points.iter().any(|t| (vec2(t[0], t[1]) - q).length() <= r + s.width / 2.0));
                done = n.ink.len() != before;
            }
        }
    }
    done
}

/// A start for the demo data: a little sketch of a box and an arrow.
pub fn demo_ink() -> Vec<Ink> {
    let line = |a: Pos2, b: Pos2, n: usize| (0..=n).map(|k| a + (b - a) * (k as f32 / n as f32)).map(|q| [q.x, q.y, 0.8]).collect::<Vec<_>>();
    let mut boxed = line(pos2(40.0, 40.0), pos2(220.0, 40.0), 12);
    boxed.extend(line(pos2(220.0, 40.0), pos2(220.0, 130.0), 8));
    boxed.extend(line(pos2(220.0, 130.0), pos2(40.0, 130.0), 12));
    boxed.extend(line(pos2(40.0, 130.0), pos2(40.0, 40.0), 8));
    let mut arrow = line(pos2(240.0, 85.0), pos2(400.0, 85.0), 12);
    arrow.extend(line(pos2(400.0, 85.0), pos2(380.0, 70.0), 3));
    vec![Ink { color: 2, width: 3.0, points: boxed }, Ink { color: 1, width: 4.0, points: arrow }]
}
