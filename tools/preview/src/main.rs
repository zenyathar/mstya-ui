#![forbid(unsafe_code)]
use mstya_core::{Snapshot, StateStore, Transition, Vital, Vitals};
use mstya_render_api::{atlas, AtlasImage, Color, DrawList, Quad, UvRect};
use mstya_widgets::{build_frame_with_atlas, Theme};
use std::{fmt::Write as _, path::PathBuf};
// CPU-only nearest-neighbor approximation of the same atlas. A single SVG
// opacity group applies straight alpha once; geometry is identical to DX11.
fn textured_rect(svg: &mut String, q: &Quad, image: Option<&AtlasImage>) -> std::fmt::Result {
    let r = q.rect;
    let Color(red, green, blue, alpha) = q.color;
    let (width, height, rgba) = image.map_or((atlas::ATLAS_WIDTH, atlas::ATLAS_HEIGHT, &atlas::ATLAS_RGBA[..]), |a| (a.width() as usize, a.height() as usize, a.rgba()));
    let columns = 64;
    let rows = 16;
    write!(svg, r#"<g shape-rendering="crispEdges" opacity="{}">"#, alpha as f32 / 255.)?;
    for y in 0..rows {
        for x in 0..columns {
            let uv = q.uv.at((x as f32 + 0.5) / columns as f32, (y as f32 + 0.5) / rows as f32);
            let tx = ((uv[0] * width as f32) as usize).min(width - 1);
            let ty = ((uv[1] * height as f32) as usize).min(height - 1);
            let p = &rgba[(ty * width + tx) * 4..][..4];
            if p[3] == 0 { continue; }
            let tint = |c: u8, value: u8| (c as u16 * value as u16 + 127) / 255;
            write!(svg, r##"<rect x="{}" y="{}" width="{}" height="{}" fill="#{:02x}{:02x}{:02x}" opacity="{}"/>"##,
                r.x + r.w * x as f32 / columns as f32,
                r.y + r.h * y as f32 / rows as f32,
                r.w / columns as f32, r.h / rows as f32,
                tint(red,p[0]), tint(green,p[1]), tint(blue,p[2]), p[3] as f32 / 255.)?;
        }
    }
    svg.push_str("</g>");
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let output = PathBuf::from(args.next().unwrap_or_else(|| "preview".into()));
    let w: u32 = args.next().unwrap_or_else(|| "1280".into()).parse()?;
    let h: u32 = args.next().unwrap_or_else(|| "720".into()).parse()?;
    let theme_path = args.next().map(PathBuf::from);
    let png_path = args.next().map(PathBuf::from);
    if args.next().is_some() || (png_path.is_some() && theme_path.is_none()) {
        return Err("usage: mstya-preview [output-dir] [width] [height] [theme-file] [atlas-png]".into());
    }
    let theme = match &theme_path {
        Some(path) => Theme::load(path)?,
        None => Theme::default(),
    };
    let image = if theme.artisan {
        let path = png_path.or_else(|| theme_path.as_ref().map(|p| p.with_extension("png"))).ok_or("missing atlas path")?;
        Some(AtlasImage::load_png(&path)?)
    } else { None };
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
        build_frame_with_atlas(&s, w, h, &theme, image.as_ref(), &mut draws).map_err(|e| format!("frame: {e:?}"))?;
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="100%" height="100%" fill="#252d30"/><text x="20" y="32" font-family="sans-serif" font-size="18" fill="#d5d5cd">MSTYA UI / {name}</text>"##
        );
        for q in draws.quads() {
            if image.is_some() || q.uv != UvRect::default() {
                textured_rect(&mut svg, q, image.as_ref())?;
                continue;
            }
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
