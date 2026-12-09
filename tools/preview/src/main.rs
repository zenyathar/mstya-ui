#![forbid(unsafe_code)]
use mstya_core::{Snapshot, StateStore, Transition, Vital, Vitals};
use mstya_render_api::DrawList;
use mstya_widgets::{build_frame, Theme};
use std::{fmt::Write as _, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(args.next().unwrap_or_else(|| "preview".into()));
    let w: u32 = args.next().unwrap_or_else(|| "1280".into()).parse()?;
    let h: u32 = args.next().unwrap_or_else(|| "720".into()).parse()?;
    let theme = match args.next() {
        Some(path) => Theme::load(std::path::Path::new(&path))?,
        None => Theme::default(),
    };
    if args.next().is_some() {
        return Err("usage: mstya-preview [output-dir] [width] [height] [theme-file]".into());
    }
    std::fs::create_dir_all(&output)?;
    let mut s = StateStore::new();
    let mut draws = DrawList::new();
    for (name, combat, alive, values) in [
        ("exploration", false, true, [100., 100., 100.]),
        ("sprint", false, true, [100., 100., 43.]),
        ("combat", true, true, [65., 82., 34.]),
        ("death", true, false, [0., 30., 20.]),
        ("loading", false, false, [0., 0., 0.]),
        ("reloaded", false, true, [95., 100., 100.]),
    ] {
        if name == "loading" {
            s.transition(Transition::BeginLoad)
                .map_err(|e| format!("transition: {e:?}"))?;
        } else {
            let event = if name == "reloaded" {
                Transition::LoadSucceeded
            } else {
                Transition::NewGame
            };
            let g = s
                .transition(event)
                .map_err(|e| format!("transition: {e:?}"))?;
            let v = values.map(|current| Vital {
                current,
                maximum: 100.,
            });
            s.publish(Snapshot {
                generation: g,
                sequence: 1,
                vitals: Vitals {
                    health: v[0],
                    magicka: v[1],
                    stamina: v[2],
                },
                in_combat: combat,
                sneaking: false,
                alive,
            })
            .map_err(|e| format!("snapshot: {e:?}"))?;
        }
        build_frame(&s, w, h, &theme, &mut draws).map_err(|e| format!("frame: {e:?}"))?;
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="100%" height="100%" fill="#252d30"/><text x="20" y="32" font-family="sans-serif" font-size="18" fill="#d5d5cd">MSTYA UI / {name}</text>"##
        );
        for q in draws.quads() {
            let r = q.rect;
            let mstya_render_api::Color(red, green, blue, a) = q.color;
            write!(
                svg,
                r##"<rect x="{}" y="{}" width="{}" height="{}" fill="#{:02x}{:02x}{:02x}" opacity="{}"/>"##,
                r.x,
                r.y,
                r.w,
                r.h,
                red,
                green,
                blue,
                a as f32 / 255.
            )?;
        }
        svg.push_str("</svg>\n");
        std::fs::write(output.join(format!("{name}.svg")), svg)?;
        println!(
            "{name}: {} draw commands; {:?}",
            draws.quads().len(),
            s.phase()
        );
    }
    Ok(())
}
