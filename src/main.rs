//! Oxitask: a Trello-style to-do board with a per-day work log and an
//! end-of-day report, following the HyDE wallbash theme like the other Oxi apps.

mod app;
mod board;
mod daylog;
mod model;
mod notes;
mod phone;
mod qr;
mod sync;
mod report;
mod sysfont;
mod theme;

use std::path::PathBuf;

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

const USAGE: &str = "usage:
  oxitask                              open the board
  oxitask log \"text\"                   log a loose line for today
  oxitask log --card \"name\" \"text\"     log a line on a card for today
  oxitask report [YYYY-MM-DD]          print a day's report (today by default)
  oxitask --screenshot <file.png>      draw a demo board, save it as PNG, exit
  oxitask --self-test <file.json>      drive the demo board, save what worked, exit

Hyprland, for example:
  bind = SUPER, L, exec, oxitask log \"$(rofi -dmenu -p 'Topic')\"

Data lives in ~/.local/share/oxitask (OXITASK_DATA points elsewhere).";

pub enum Mode {
    Normal,
    Screenshot(PathBuf),
    SelfTest(PathBuf),
}

fn cli_log(args: &[String]) -> Result<String, String> {
    let mut topic = None;
    let mut words = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            // --card is kept so older key bindings still work.
            "--topic" | "-t" | "--card" | "-c" => topic = Some(it.next().ok_or("--topic needs a topic name")?.trim().to_string()),
            _ => words.push(a.clone()),
        }
    }
    let text = words.join(" ").trim().to_string();
    if text.is_empty() {
        return Err("nothing to log (an empty line, maybe the rofi prompt was closed)".into());
    }
    if topic.as_deref() == Some("") {
        return Err("the topic name is empty".into());
    }
    let dir = model::default_dir();
    let (store, _) = model::Store::load(&dir);
    let day = model::today(&store.settings);
    model::inbox_append(&dir, &model::InboxEntry { day, card: None, title: String::new(), topic: topic.clone(), text: text.clone() }).map_err(|e| format!("couldn't save: {e}"))?;
    Ok(match topic {
        Some(t) => format!("Added under {t}: {text}"),
        None => format!("Added topic: {text}"),
    })
}

fn cli_report(args: &[String]) -> Result<String, String> {
    let dir = model::default_dir();
    let (mut store, _) = model::Store::load(&dir);
    model::Store::merge(&mut store.log, model::inbox_peek(&dir));
    let day = match args.first() {
        None => model::today(&store.settings),
        Some(d) => chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| format!("\"{d}\" isn't a date like 2026-11-25"))?,
    };
    Ok(report::for_day(&store, day))
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str);
    if matches!(first, Some("-h" | "--help" | "help")) {
        println!("{USAGE}");
        return Ok(());
    }
    if let Some(cmd @ ("log" | "report")) = first {
        let r = if cmd == "log" { cli_log(&args[1..]) } else { cli_report(&args[1..]) };
        match r {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("oxitask: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let path_after = |flag: &str| args.iter().position(|a| a == flag).and_then(|k| args.get(k + 1)).map(PathBuf::from);
    let mode = match (path_after("--screenshot"), path_after("--self-test")) {
        (Some(p), _) => Mode::Screenshot(p),
        (None, Some(p)) => Mode::SelfTest(p),
        _ if args.is_empty() => Mode::Normal,
        _ => {
            eprintln!("oxitask: unknown option {}\n{USAGE}", args.join(" "));
            std::process::exit(2);
        }
    };
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Oxitask")
        .with_app_id(env!("CARGO_PKG_NAME"))
        .with_inner_size([1360.0, 820.0])
        .with_min_inner_size([640.0, 420.0])
        .with_icon(std::sync::Arc::new(eframe::icon_data::from_png_bytes(include_bytes!("../oxitask.png")).unwrap_or_default()));
    if !matches!(mode, Mode::Normal) {
        // A check takes its picture without taking focus from what you're doing.
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(env!("CARGO_PKG_NAME"), options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, mode)))))
}
