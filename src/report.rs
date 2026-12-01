//! The end-of-day message: "MM.DD:", then every card logged that day with its
//! lines and the loose lines, four more spaces per level, "- " before each
//! line, and a colon at the end of exactly the lines that have lines under them.

use crate::model::{Block, Store};
use chrono::NaiveDate;

/// One report line before formatting: level 1 is a card or a loose line.
fn items(blocks: &[Block], title: impl Fn(&Block) -> String) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for b in blocks {
        let lines: Vec<(usize, String)> = b.lines.iter().map(|l| (l.depth as usize, clean(&l.text))).filter(|(_, t)| !t.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let base = if b.card.is_some() {
            out.push((1, clean(&title(b))));
            2
        } else {
            1
        };
        // A line can't sit deeper than one below the line above it.
        let mut prev = base - 1;
        for (d, t) in lines {
            let lvl = (base + d).min(prev + 1);
            out.push((lvl, t));
            prev = lvl;
        }
    }
    out
}

/// Tabs become spaces and spaces around the text go; nothing else changes.
fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ").trim().to_string()
}

pub fn render(day: NaiveDate, blocks: &[Block], title: impl Fn(&Block) -> String) -> String {
    let items = items(blocks, title);
    // The date and the short English weekday: "11.26 Thu:".
    let mut out = format!("{}:", day.format("%m.%d %a"));
    for (i, (lvl, text)) in items.iter().enumerate() {
        let parent = items.get(i + 1).is_some_and(|(next, _)| next > lvl);
        let body = text.trim_end_matches(':').trim_end();
        let body = if body.is_empty() { text.as_str() } else { body };
        out.push('\n');
        out.push_str(&" ".repeat(4 * lvl));
        out.push_str("- ");
        out.push_str(body);
        if parent {
            out.push(':');
        }
    }
    out
}

pub fn for_day(store: &Store, day: NaiveDate) -> String {
    render(day, store.log.day(day), |b| store.block_title(b))
}

/// Text from the editable preview made safe to paste: no tabs, no trailing
/// spaces, no blank lines.
pub fn tidy(s: &str) -> String {
    s.lines().map(|l| l.replace('\t', "    ").trim_end().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    const EXAMPLE: &str = "11.25 Wed:
    - Sötét téma:
        - Ne villanjon váltáskor:
            - Közös színek: egy helyről
            - Ez a menüt is átszínezi -> Annával átbeszélve, így jó
        - Új branch: 2026-11-25_sam_sotet-tema
        - Commit
    - Peti 1:1 megeszélés
    - Kiadás az új módszerrel:
        - Zoli-t beraktam reviewrnek
        - Jóváhagyta
        - Terminál:
            - állapot ellenőrzés
            - frissítés
        - Mégegy ilyen kiadás
    - Gábor: Verziókezelő használat tutorial";

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
    }

    /// Logs a line and gives it a depth, the way Tab does.
    fn log(s: &mut Store, d: NaiveDate, card: Option<Id>, depth: u8, text: &str) {
        let c = card.map(|c| (c, s.boards.card(c).unwrap().title.clone()));
        let (bi, _) = s.log.add_line(d, c.as_ref().map(|(i, t)| (*i, t.as_str())), text);
        let lines = &mut s.log.days.get_mut(&d).unwrap()[bi].lines;
        let i = lines.len() - 1;
        for _ in 0..depth {
            assert!(indent(lines, i));
        }
    }

    #[test]
    fn the_real_example_byte_for_byte() {
        let dir = crate::model::tests::temp_dir("example");
        let mut s = Store::load(&dir).0;
        s.settings.user = "sam".into();
        let list = s.boards.boards[0].lists[1].id;
        let tema = s.boards.add_card(list, "Sötét téma").unwrap();
        let elesites = s.boards.add_card(list, "Kiadás az új módszerrel").unwrap();
        let (d, c) = (day(25), Some(tema));
        log(&mut s, d, c, 0, "Ne villanjon váltáskor");
        log(&mut s, d, c, 1, "Közös színek: egy helyről");
        log(&mut s, d, c, 1, "Ez a menüt is átszínezi -> Annával átbeszélve, így jó");
        let branch = branch_name(d, &s.settings.user, "Sötét téma");
        log(&mut s, d, c, 0, &format!("Új branch: {branch}"));
        log(&mut s, d, c, 0, "Commit");
        log(&mut s, d, None, 0, "Peti 1:1 megeszélés");
        let c = Some(elesites);
        log(&mut s, d, c, 0, "Zoli-t beraktam reviewrnek");
        log(&mut s, d, c, 0, "Jóváhagyta");
        log(&mut s, d, c, 0, "Terminál:");
        log(&mut s, d, c, 1, "állapot ellenőrzés");
        log(&mut s, d, c, 1, "frissítés ");
        log(&mut s, d, c, 0, "Mégegy ilyen kiadás");
        log(&mut s, d, None, 0, "Gábor: Verziókezelő használat tutorial");
        // Work on the same card the next day stays out of this report.
        log(&mut s, day(26), Some(tema), 0, "Tesztelés");
        // Saved and read back, as after a restart.
        s.save_log().unwrap();
        s.save_boards().unwrap();
        let s = Store::load(&dir).0;
        let r = for_day(&s, d);
        assert_eq!(r.as_bytes(), EXAMPLE.as_bytes(), "\n{r}");
        assert_eq!(for_day(&s, day(26)), "11.26 Thu:\n    - Sötét téma:\n        - Tesztelés");
    }

    #[test]
    fn second_example_byte_for_byte() {
        const WANT: &str = "11.26 Thu:
    - Ikon méret állítás:
        - Nem minden képernyőn látszik jól a nagy ikon
        - A tényleges méretből számolt szélesség kell
        - Tesztelés 3 különböző mérettel, 2 képernyőn -> mindkettő jól rajzolja ki őket
        - Új branch: 2026-11-26_sam_ikon-meret
        - Commit
        - Sent for review
    - Bezárás mentés nélkül:
        - Beállítások oldalon nem működik a gomb
        - Javítva
        - Többi bezárás gomb vizsgálata -> nem találtam mégegy ilyet ahol rosszul működött volna";
        let dir = crate::model::tests::temp_dir("example2");
        let mut s = Store::load(&dir).0;
        let list = s.boards.boards[0].lists[1].id;
        let ikon = s.boards.add_card(list, "Ikon méret állítás").unwrap();
        let bezaras = s.boards.add_card(list, "Bezárás mentés nélkül").unwrap();
        let d = day(26);
        for t in [
            "Nem minden képernyőn látszik jól a nagy ikon",
            "A tényleges méretből számolt szélesség kell",
            "Tesztelés 3 különböző mérettel, 2 képernyőn -> mindkettő jól rajzolja ki őket",
            "Új branch: 2026-11-26_sam_ikon-meret",
            "Commit",
            "Sent for review",
        ] {
            log(&mut s, d, Some(ikon), 0, t);
        }
        for t in ["Beállítások oldalon nem működik a gomb", "Javítva", "Többi bezárás gomb vizsgálata -> nem találtam mégegy ilyet ahol rosszul működött volna"] {
            log(&mut s, d, Some(bezaras), 0, t);
        }
        assert_eq!(for_day(&s, d).as_bytes(), WANT.as_bytes());
        // The same message written in Messages, without any card: topics with details under them.
        let mut m = Store::load(&crate::model::tests::temp_dir("example2-messages")).0;
        for (i, l) in WANT.lines().skip(1).enumerate() {
            let depth = (l.len() - l.trim_start().len()) / 4 - 1;
            let text = l.trim_start().trim_start_matches("- ");
            let text = if i == 0 || text == "Bezárás mentés nélkül:" { text.trim_end_matches(':') } else { text };
            log(&mut m, d, None, 0, text);
            let lines = &mut m.log.days.get_mut(&d).unwrap()[0].lines;
            lines.last_mut().unwrap().depth = depth as u8;
        }
        assert_eq!(m.log.day(d).len(), 1);
        assert_eq!(for_day(&m, d).as_bytes(), WANT.as_bytes());
        // The branch button makes its name from the whole card title.
        assert_eq!(branch_name(d, "sam", "Ikon méret állítás"), "2026-11-26_sam_ikon-meret-allitas");
    }

    fn block(card: Option<Id>, title: &str, lines: &[(u8, &str)]) -> Block {
        Block { card, title: title.into(), lines: lines.iter().enumerate().map(|(i, (d, t))| Line { id: i as Id, depth: *d, text: t.to_string() }).collect() }
    }

    fn r(blocks: &[Block]) -> String {
        render(day(3), blocks, |b| b.title.clone())
    }

    #[test]
    fn colon_rule() {
        let b = [block(Some(1), "Kártya:", &[(0, "Szülő:"), (1, "gyerek:"), (0, "a: b"), (0, "c:")]), block(None, "", &[(0, "laza:"), (0, "x")])];
        assert_eq!(r(&b), "11.03 Tue:\n    - Kártya:\n        - Szülő:\n            - gyerek\n        - a: b\n        - c\n    - laza\n    - x");
        // A card with nothing logged that day isn't listed; a lone colon stays.
        let b = [block(Some(1), "Üres", &[(0, "  ")]), block(None, "", &[(0, ":")])];
        assert_eq!(r(&b), "11.03 Tue:\n    - :");
    }

    #[test]
    fn indentation_and_cleanup() {
        let b = [block(None, "", &[(0, "\tegy  "), (1, "kettő"), (2, "három"), (3, "négy"), (4, "öt"), (5, "hat \"idézet\" -> nyíl"), (5, "hat")])];
        let out = r(&b);
        assert_eq!(out, "11.03 Tue:\n    - egy:\n        - kettő:\n            - három:\n                - négy:\n                    - öt:\n                        - hat \"idézet\" -> nyíl\n                        - hat");
        assert!(!out.contains('\t') && !out.lines().any(|l| l.ends_with(' ') || l.trim().is_empty()));
        // Too deep a jump is pulled up to one level below the line above.
        let b = [block(Some(1), "K", &[(3, "mély")])];
        assert_eq!(r(&b), "11.03 Tue:\n    - K:\n        - mély");
    }

    #[test]
    fn ordering_follows_first_entry() {
        let mut log = Log::default();
        let d = day(3);
        log.add_line(d, Some((2, "Második kártya")), "b1");
        log.add_line(d, None, "laza");
        log.add_line(d, Some((1, "Első kártya")), "a1");
        log.add_line(d, Some((2, "Második kártya")), "b2");
        log.add_line(d, Some((2, "Második kártya")), "b2");
        let out = render(d, log.day(d), |b| b.title.clone());
        assert_eq!(out, "11.03 Tue:\n    - Második kártya:\n        - b1\n        - b2\n        - b2\n    - laza\n    - Első kártya:\n        - a1");
    }

    #[test]
    fn preview_tidy() {
        assert_eq!(tidy("11.25:  \n\n\t- a \n"), "11.25:\n    - a");
    }
}
