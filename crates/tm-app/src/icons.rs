//! Texture cache for library and custom icons (rasterised once per size and
//! colour; glyph icons are drawn as vectors and need no texture).

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use tm_diagram::doc::{Color, Document, IconRef};

#[derive(Default)]
pub struct IconCache {
    map: HashMap<(String, [u8; 4], u32), Option<TextureHandle>>,
}

impl IconCache {
    pub fn clear(&mut self) {
        self.map.clear();
    }

    /// Texture for a non-glyph icon at `px` device pixels, tinted with `color`
    /// (library icons only; custom icons keep their own colours).
    pub fn get(&mut self, ctx: &egui::Context, doc: &Document, icon: &IconRef, color: Color, px: u32) -> Option<TextureHandle> {
        let px = px.clamp(16, 256).next_power_of_two();
        let (key, tint) = match icon {
            IconRef::Glyph(_) => return None,
            IconRef::Library(n) => (format!("lib:{n}"), color.0),
            IconRef::Custom(id) => (format!("custom:{id}"), [0; 4]),
        };
        let k = (key, tint, px);
        if let Some(t) = self.map.get(&k) {
            return t.clone();
        }
        let tex = (|| {
            let (w, h, rgba) = match icon {
                IconRef::Library(n) => {
                    let svg = tm_diagram::library::colored_svg(n, &color.to_hex())?;
                    tm_diagram::export::rasterize_icon_svg(svg.as_bytes(), px).ok()?
                }
                IconRef::Custom(id) => {
                    let ic = doc.icons.iter().find(|i| &i.id == id)?;
                    let bytes = b64_decode(&ic.data_b64)?;
                    if ic.format == "svg" {
                        tm_diagram::export::rasterize_icon_svg(&bytes, px).ok()?
                    } else {
                        let img = image::load_from_memory(&bytes).ok()?.thumbnail(px, px).to_rgba8();
                        (img.width(), img.height(), img.into_raw())
                    }
                }
                IconRef::Glyph(_) => return None,
            };
            let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            Some(ctx.load_texture(format!("{:?}", k), ci, TextureOptions::LINEAR))
        })();
        self.map.insert(k, tex.clone());
        tex
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(B64[(n >> 18) as usize & 63] as char);
        s.push(B64[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    s
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn b64_roundtrip() {
        for n in 0..10 {
            let d: Vec<u8> = (0..n).map(|i| (i * 37) as u8).collect();
            assert_eq!(super::b64_decode(&super::b64_encode(&d)).unwrap(), d);
        }
    }
}
