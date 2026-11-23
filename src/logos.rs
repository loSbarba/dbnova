//! Database icons: the real logo when there is one (from Simple Icons, CC0, and Devicon, MIT —
//! see THIRD-PARTY.md), on a rounded neutral tile; otherwise the tile with the driver's letters.
//! `db_icon` is the one place that draws a database icon anywhere in the app.
//!
//! The logos are 128 px PNGs in assets/logos, built into the program (no download at run time).
//! At start each one is decoded once into textures of 32, 64 and 128 px, in colour and in grey
//! (for the drivers still "in arrivo"); drawing picks the smallest that is sharp at the screen's
//! density, since the GPU renderer doesn't make mipmaps.

use crate::model::DriverInfo;
use crate::theme::Palette;
use egui::{Color32, ColorImage, CornerRadius, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, pos2};
use std::collections::HashMap;
use std::sync::OnceLock;

/// driver id → logo (128 px PNG, transparent background, aspect ratio kept and centred).
const FILES: &[(&str, &[u8])] = &[
    ("sqlite", include_bytes!("../assets/logos/sqlite.png")),
    ("postgres", include_bytes!("../assets/logos/postgres.png")),
    ("mysql", include_bytes!("../assets/logos/mysql.png")),
    ("mariadb", include_bytes!("../assets/logos/mariadb.png")),
    ("mongodb", include_bytes!("../assets/logos/mongodb.png")),
    ("sqlserver", include_bytes!("../assets/logos/sqlserver.png")),
    ("timescale", include_bytes!("../assets/logos/timescale.png")),
    ("cockroach", include_bytes!("../assets/logos/cockroach.png")),
    ("tidb", include_bytes!("../assets/logos/tidb.png")),
    ("oracle", include_bytes!("../assets/logos/oracle.png")),
    ("duckdb", include_bytes!("../assets/logos/duckdb.png")),
    ("snowflake", include_bytes!("../assets/logos/snowflake.png")),
    ("redis", include_bytes!("../assets/logos/redis.png")),
    ("cassandra", include_bytes!("../assets/logos/cassandra.png")),
    ("elastic", include_bytes!("../assets/logos/elastic.png")),
    ("h2", include_bytes!("../assets/logos/h2.png")),
    ("firebird", include_bytes!("../assets/logos/firebird.png")),
    ("yugabyte", include_bytes!("../assets/logos/yugabyte.png")),
    ("neon", include_bytes!("../assets/logos/neon.png")),
    ("supabase", include_bytes!("../assets/logos/supabase.png")),
    ("cratedb", include_bytes!("../assets/logos/cratedb.png")),
    ("planetscale", include_bytes!("../assets/logos/planetscale.png")),
    ("singlestore", include_bytes!("../assets/logos/singlestore.png")),
    ("doris", include_bytes!("../assets/logos/doris.png")),
    ("oceanbase", include_bytes!("../assets/logos/oceanbase.png")),
    ("clickhouse-my", include_bytes!("../assets/logos/clickhouse-my.png")),
    ("azuresql", include_bytes!("../assets/logos/azuresql.png")),
    ("cosmos", include_bytes!("../assets/logos/cosmos.png")),
    ("ferretdb", include_bytes!("../assets/logos/ferretdb.png")),
];

/// Sizes kept for each logo, in pixels.
const SIZES: [u32; 3] = [32, 64, 128];
/// Space between the tile's edge and the logo, as a share of the tile.
const PAD: f32 = 0.14;

struct Logo {
    /// (pixel size, colour, grey), smallest first
    sizes: Vec<(u32, TextureHandle, TextureHandle)>,
    /// a very light logo (yellow…): drawn on a dark tile instead of a light one
    light: bool,
}

static LOGOS: OnceLock<HashMap<&'static str, Logo>> = OnceLock::new();

/// Relative brightness (0..1) of the visible pixels.
fn brightness(img: &image::RgbaImage) -> f32 {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for p in img.pixels() {
        let a = p[3] as f32 / 255.0;
        if a > 0.1 {
            sum += a * (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
            weight += a;
        }
    }
    if weight > 0.0 { sum / weight } else { 0.0 }
}

fn grey(img: &image::RgbaImage) -> image::RgbaImage {
    let mut g = img.clone();
    for p in g.pixels_mut() {
        let l = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8;
        *p = image::Rgba([l, l, l, p[3]]);
    }
    g
}

fn texture(ctx: &egui::Context, name: String, img: &image::RgbaImage) -> TextureHandle {
    let ci = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    ctx.load_texture(name, ci, TextureOptions::LINEAR)
}

/// Decodes every logo once (call at start; later calls do nothing).
pub fn load(ctx: &egui::Context) {
    LOGOS.get_or_init(|| {
        let mut map = HashMap::new();
        for (id, bytes) in FILES {
            let Ok(img) = image::load_from_memory_with_format(bytes, image::ImageFormat::Png) else { continue };
            let img = img.to_rgba8();
            let light = brightness(&img) > 0.7;
            let sizes = SIZES
                .iter()
                .map(|&s| {
                    let scaled = if s == img.width() { img.clone() } else { image::imageops::resize(&img, s, s, image::imageops::FilterType::Lanczos3) };
                    (s, texture(ctx, format!("logo-{id}-{s}"), &scaled), texture(ctx, format!("logo-{id}-{s}-grey"), &grey(&scaled)))
                })
                .collect();
            map.insert(*id, Logo { sizes, light });
        }
        map
    });
}

/// Whether a driver has a real logo.
#[cfg(test)]
pub fn has_logo(driver_id: &str) -> bool {
    FILES.iter().any(|(id, _)| *id == driver_id)
}

/// Draws a database's icon in `rect`: its logo on a neutral tile, or the tile with its letters.
/// `dim`: the driver isn't available yet (grey, more transparent).
pub fn db_icon(painter: &egui::Painter, rect: Rect, d: &DriverInfo, p: &Palette, dim: bool) {
    let logo = LOGOS.get().and_then(|m| m.get(d.id));
    let Some(logo) = logo else {
        letters(painter, rect, d.badge, d.color, dim);
        return;
    };
    let radius = CornerRadius::same((rect.width() * 0.22) as u8);
    // neutral tile: light for most logos, dark for very light ones; slightly dimmer in dark theme
    let (fill, border) = match (logo.light, p.dark) {
        (true, _) => (Color32::from_rgb(42, 47, 55), Color32::from_rgb(58, 64, 74)),
        (false, false) => (Color32::from_rgb(243, 244, 246), Color32::from_rgb(222, 226, 232)),
        (false, true) => (Color32::from_rgb(228, 231, 236), Color32::from_rgb(200, 205, 214)),
    };
    // "in arrivo": the same tile a little transparent, the logo in grey (see below)
    let alpha = if dim { 0.7 } else { 1.0 };
    painter.rect_filled(rect, radius, fill.gamma_multiply(alpha));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, border.gamma_multiply(alpha)), StrokeKind::Inside);
    // the logo keeps its proportions (square file, centred inside it) with a small margin
    let inner = rect.shrink(rect.width() * PAD);
    let need = (inner.width() * painter.ctx().pixels_per_point()).ceil() as u32;
    let (_, colour, grey) = logo.sizes.iter().find(|(s, ..)| *s >= need).unwrap_or_else(|| logo.sizes.last().expect("sizes"));
    let (tex, tint) = if dim { (grey, Color32::from_white_alpha(170)) } else { (colour, Color32::WHITE) };
    painter.image(tex.id(), inner, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

/// The tile with the driver's letters, for databases without a logo in the collections.
fn letters(painter: &egui::Painter, rect: Rect, text: &str, rgb: [u8; 3], dim: bool) {
    let mut col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    if dim {
        col = col.gamma_multiply(0.35);
    }
    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.22) as u8), col);
    let size = rect.width() * if text.len() > 2 { 0.30 } else { 0.40 };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, crate::theme::semibold(size), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_logo_is_a_square_128_png_of_a_known_driver() {
        for (id, bytes) in FILES {
            let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!((img.width(), img.height()), (128, 128), "{id}");
            assert!(crate::model::drivers().iter().any(|d| d.id == *id), "{id} is not a driver");
        }
        // drivers without a logo keep their letters
        assert!(!has_logo("csv") && !has_logo("redshift") && has_logo("sqlite"));
    }

    #[test]
    fn light_logos_get_a_dark_tile() {
        let get = |id: &str| image::load_from_memory(FILES.iter().find(|f| f.0 == id).unwrap().1).unwrap().to_rgba8();
        assert!(brightness(&get("duckdb")) > 0.7);
        assert!(brightness(&get("mariadb")) < 0.7);
        assert!(brightness(&get("postgres")) < 0.7);
    }
}
