//! Versioned, dependency-free theme configuration. No engine or GPU objects.
use mstya_layout::{Anchor, VitalsLayout};
use mstya_render_api::Color;
use crate::{Artisan, Sprite};
use std::{fmt, io::Read, path::Path};

pub const MAX_THEME_BYTES: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub outline: Color,
    pub background: Color,
    /// Magicka, health, stamina: identical to the slot order.
    pub fill: [Color; 3],
    pub layout: VitalsLayout,
    pub inset_ratio: f32,
    /// Opt-in built-in atlas; old theme files remain solid.
    pub textured: bool,
    pub artisan: bool,
    pub sprites: Artisan,
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            outline: Color(188, 190, 185, 225),
            background: Color(14, 17, 19, 220),
            fill: [
                Color(61, 97, 140, 245),
                Color(147, 67, 61, 245),
                Color(84, 119, 73, 245),
            ],
            layout: VitalsLayout::default(),
            inset_ratio: 0.15,
            textured: false,
            artisan: false,
            sprites: Artisan::default(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeError {
    /// 0 indicates a file-wide error (e.g. missing version).
    pub line: u32,
    pub message: &'static str,
}
impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "theme line {}: {}", self.line, self.message)
    }
}
impl std::error::Error for ThemeError {}

fn color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color(
        byte(0)?,
        byte(2)?,
        byte(4)?,
        if hex.len() == 8 { byte(6)? } else { 255 },
    ))
}
fn anchor(value: &str) -> Option<Anchor> {
    Some(match value {
        "top-left" => Anchor::TopLeft,
        "top-center" => Anchor::TopCenter,
        "top-right" => Anchor::TopRight,
        "center-left" => Anchor::CenterLeft,
        "center" => Anchor::Center,
        "center-right" => Anchor::CenterRight,
        "bottom-left" => Anchor::BottomLeft,
        "bottom-center" => Anchor::BottomCenter,
        "bottom-right" => Anchor::BottomRight,
        _ => return None,
    })
}
fn number(value: &str, min: f32, max: f32) -> Option<f32> {
    let v: f32 = value.parse().ok()?;
    (min..=max).contains(&v).then_some(v)
}
impl Theme {
    pub fn valid(&self) -> bool {
        self.layout.valid() && (0.02..=0.45).contains(&self.inset_ratio)
            && (!self.artisan || (!self.textured && self.sprites.valid()))
    }
    /// Parse transactionally over defaults. Unknown/duplicate keys are errors.
    /// Format is MSTYA key=value v1, not TOML. Only whole-line comments.
    pub fn parse(bytes: &[u8]) -> Result<Self, ThemeError> {
        let err = |line, message| ThemeError { line, message };
        if bytes.len() > MAX_THEME_BYTES {
            return Err(err(0, "file too large"));
        }
        let text = std::str::from_utf8(bytes).map_err(|_| err(0, "expected UTF-8"))?;
        let mut theme = Self::default();
        let mut seen = 0u32;
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let n = (i + 1) as u32;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| err(n, "expected key=value"))?;
            let value = value.trim();
            let invalid = || err(n, "invalid value or out of range");
            let key = key.trim();
            let index = match key {
                "version" => 0,
                "outline" => 1,
                "background" => 2,
                "magicka" => 3,
                "health" => 4,
                "stamina" => 5,
                "anchor" => 6,
                "width" => 7,
                "height" => 8,
                "gap" => 9,
                "offset_x" => 10,
                "offset_y" => 11,
                "inset_ratio" => 12,
                "texture" => 13,
                "sprite_frame" => 14,
                "sprite_track" => 15,
                "sprite_fill" => 16,
                "sprite_cap" => 17,
                "frame_slice" => 18,
                "frame_border" => 19,
                "cap_width" => 20,
                _ => return Err(err(n, "unknown key")),
            };
            let mask = 1u32 << index;
            if seen & mask != 0 {
                return Err(err(n, "duplicate key"));
            }
            seen |= mask;
            match index {
                0 => {
                    if value != "1" {
                        return Err(err(n, "unsupported version"));
                    }
                }
                1 => theme.outline = color(value).ok_or_else(invalid)?,
                2 => theme.background = color(value).ok_or_else(invalid)?,
                3..=5 => theme.fill[index - 3] = color(value).ok_or_else(invalid)?,
                6 => theme.layout.anchor = anchor(value).ok_or_else(invalid)?,
                7 => theme.layout.width = number(value, 16., 1200.).ok_or_else(invalid)?,
                8 => theme.layout.height = number(value, 4., 80.).ok_or_else(invalid)?,
                9 => theme.layout.gap = number(value, 0., 100.).ok_or_else(invalid)?,
                10 => theme.layout.offset_x = number(value, -1000., 1000.).ok_or_else(invalid)?,
                11 => theme.layout.offset_y = number(value, -1000., 1000.).ok_or_else(invalid)?,
                12 => theme.inset_ratio = number(value, 0.02, 0.45).ok_or_else(invalid)?,
                13 => match value {
                    "none" => {},
                    "nordic" => theme.textured = true,
                    "artisan" => theme.artisan = true,
                    _ => return Err(invalid()),
                },
                14 => theme.sprites.frame = Sprite::parse(value).ok_or_else(invalid)?,
                15 => theme.sprites.track = Sprite::parse(value).ok_or_else(invalid)?,
                16 => theme.sprites.fill = Sprite::parse(value).ok_or_else(invalid)?,
                17 => theme.sprites.cap = if value == "none" { None } else { Some(Sprite::parse(value).ok_or_else(invalid)?) },
                18 => theme.sprites.slice = value.parse::<u32>().ok().filter(|v| (1..=128).contains(v)).ok_or_else(invalid)?,
                19 => theme.sprites.border = number(value, 0.5, 32.).ok_or_else(invalid)?,
                20 => theme.sprites.cap_width = number(value, 0.5, 64.).ok_or_else(invalid)?,
                _ => unreachable!(),
            }
        }
        if seen & 1 == 0 {
            return Err(err(0, "missing version=1"));
        }
        if !theme.valid() || (!theme.artisan && seen & !((1u32 << 14)-1) != 0) {
            return Err(err(0, "invalid artisan sprite configuration"));
        }
        Ok(theme)
    }
    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take((MAX_THEME_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        Ok(Self::parse(&bytes)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_default_matches_code() {
        assert_eq!(
            Theme::parse(include_bytes!("../../../assets/themes/first-blood.theme")).unwrap(),
            Theme::default()
        );
        assert!(
            Theme::parse(include_bytes!("../../../assets/themes/nordic-soul.theme"))
                .unwrap()
                .valid()
        );
    }
    #[test]
    fn overrides_and_crlf() {
        let t = Theme::parse(b"\xef\xbb\xbfversion=1\r\n# test\r\nhealth=#01020380\r\nanchor=top-right\r\nwidth=400\r\n").unwrap();
        assert_eq!(t.fill[1], Color(1, 2, 3, 128));
        assert_eq!(t.fill[0], Theme::default().fill[0]);
        assert_eq!(t.layout.anchor, Anchor::TopRight);
        assert_eq!(t.layout.width, 400.);
    }
    #[test]
    fn texture_opt_in_and_validation() {
        assert!(!Theme::parse(b"version=1").unwrap().textured);
        assert!(!Theme::parse(b"version=1\ntexture=none").unwrap().textured);
        assert!(Theme::parse(b"version=1\ntexture=nordic").unwrap().textured);
        assert!(Theme::parse(include_bytes!("../../../assets/themes/nordic-soul-textured.theme")).unwrap().textured);
        assert_eq!(Theme::parse(b"version=1\ntexture=external").unwrap_err().line, 2);
        assert_eq!(Theme::parse(b"version=1\ntexture=none\ntexture=nordic").unwrap_err().line, 3);
    }
    #[test]
    fn artisan_config_validation() {
        let t = Theme::parse(include_bytes!("../../../assets/themes/artisan.theme")).unwrap();
        assert!(t.artisan && !t.textured);
        assert_eq!(t.sprites.slice, 6);
        assert!(Theme::parse(b"version=1\ntexture=artisan\nsprite_cap=none").unwrap().sprites.cap.is_none());
        for data in [b"version=1\ntexture=artisan\nframe_slice=12".as_slice(),
            b"version=1\ntexture=artisan\nsprite_fill=500,0,20,2",
            b"version=1\ntexture=artisan\nsprite_track=0,0,0,1",
            b"version=1\ntexture=artisan\nframe_border=NaN",
            b"version=1\ntexture=nordic\nsprite_cap=none"] {
            assert!(Theme::parse(data).is_err());
        }
    }
    #[test]
    fn rejects_bad_config() {
        for bytes in [
            b"".as_slice(),
            b"version=2",
            b"version=1\nwidth=NaN",
            b"version=1\nheight=inf",
            b"version=1\nwidth=0",
            b"version=1\nhealth=#zzzzzz",
            b"version=1\nhealth=#1234567",
            b"version=1\nwidth=300\nwidth=400",
            b"version=1\nfoo=bar",
            b"version=1\nanchor=wrong",
            b"version=1\n\xff",
            b"version=1\ninset_ratio=.5",
        ] {
            assert!(Theme::parse(bytes).is_err(), "{:?}", bytes);
        }
        assert_eq!(Theme::parse(b"version=1\nwidth=NaN").unwrap_err().line, 2);
        assert!(Theme::parse(&vec![b' '; MAX_THEME_BYTES + 1]).is_err());
    }
}
