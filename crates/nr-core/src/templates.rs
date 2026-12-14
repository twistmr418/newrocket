//! Printable building templates at true scale: an HTML page of SVG sheets
//! in millimetres, one per printed page: a fin of each fin set (with its
//! tab), every centering ring, bulkhead and engine block (identical ones
//! once, with how many to cut), and a wrap-around guide for marking fin
//! lines on the tube.

use crate::design::{Design, Geometry};
use std::fmt::Write;

/// Usable width of the page, mm (fits A4 and US Letter with margins).
const WIDTH: f64 = 185.0;
const GAP: f64 = 8.0;
const LABEL: f64 = 9.0;
/// Usable height of a page below its heading, mm.
const PAGE: f64 = 215.0;
/// Width of a label character at the label size, mm (a generous average).
const CHAR: f64 = 1.75;

struct Item {
    w: f64,
    h: f64,
    /// SVG drawn with its top-left corner at (0, 0), mm.
    body: String,
    label: String,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn fin_item(name: &str, count: u32, outline: &[[f64; 2]], tab: Option<[f64; 3]>) -> Item {
    let pts = crate::stepexport::fin_with_tab(outline, tab);
    let mm: Vec<[f64; 2]> = pts.iter().map(|p| [p[0] * 1000.0, p[1] * 1000.0]).collect();
    let (x0, x1) = mm
        .iter()
        .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
    let (y0, y1) = mm
        .iter()
        .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    // Span up the page: tip at the top, root (y = 0) lower down.
    let path: Vec<String> = mm
        .iter()
        .map(|p| format!("{:.2},{:.2}", p[0] - x0, y1 - p[1]))
        .collect();
    let root_y = y1;
    let (r0, r1) = (
        outline.first().map_or(0.0, |p| p[0]),
        outline.last().map_or(0.0, |p| p[0]),
    );
    let body = format!(
        "<polygon points=\"{}\" class=\"cut\"/><line x1=\"{:.2}\" y1=\"{root_y:.2}\" x2=\"{:.2}\" y2=\"{root_y:.2}\" class=\"root\"/>",
        path.join(" "),
        r0.min(r1) * 1000.0 - x0,
        r0.max(r1) * 1000.0 - x0,
    );
    Item {
        w: x1 - x0,
        h: y1 - y0,
        body,
        label: format!(
            "{name}: cut {count}. Dashed line = root, along the tube{}.",
            if tab.is_some() {
                "; the tab goes through the wall"
            } else {
                ""
            }
        ),
    }
}

fn ring_item(name: &str, kind: &str, outer: f64, inner: f64, count: usize) -> Item {
    let (ro, ri) = (outer * 1000.0, inner * 1000.0);
    let mut body = format!("<circle cx=\"{ro:.2}\" cy=\"{ro:.2}\" r=\"{ro:.2}\" class=\"cut\"/>");
    if ri > 0.05 {
        let _ = write!(
            body,
            "<circle cx=\"{ro:.2}\" cy=\"{ro:.2}\" r=\"{ri:.2}\" class=\"cut\"/>"
        );
    }
    let c = 3.0f64.min(ro * 0.3);
    let _ = write!(
        body,
        "<path d=\"M{:.2},{ro:.2}h{:.2}M{ro:.2},{:.2}v{:.2}\" class=\"mark\"/>",
        ro - c,
        2.0 * c,
        ro - c,
        2.0 * c
    );
    let what = match kind {
        "bulkhead" => "bulkhead",
        "engineblock" => "engine block",
        _ => "centering ring",
    };
    let named = if name.to_lowercase().contains(what) {
        name.to_string()
    } else {
        format!("{name} ({what})")
    };
    Item {
        w: 2.0 * ro,
        h: 2.0 * ro,
        body,
        label: format!(
            "{named}: cut {count}, {:.1} mm across{}",
            2.0 * ro,
            if ri > 0.05 {
                format!(", {:.1} mm hole", 2.0 * ri)
            } else {
                String::new()
            }
        ),
    }
}

/// A strip to wrap round the tube, with a line for each fin.
fn guide_item(name: &str, count: u32, tube_radius: f64) -> Item {
    let circ = std::f64::consts::TAU * tube_radius * 1000.0;
    let h = 25.0;
    let mut body =
        format!("<rect x=\"0\" y=\"0\" width=\"{circ:.2}\" height=\"{h}\" class=\"cut\"/>");
    for k in 0..count {
        let x = circ * k as f64 / count as f64;
        let _ = write!(
            body,
            "<line x1=\"{x:.2}\" y1=\"0\" x2=\"{x:.2}\" y2=\"{h}\" class=\"fin\"/><text x=\"{:.2}\" y=\"{:.2}\" class=\"t\">{}</text>",
            x + 1.5,
            h - 3.0,
            k + 1
        );
    }
    Item {
        w: circ,
        h,
        body,
        label: format!(
            "{name}: wrap round the tube ({:.1} mm round), ends touching; mark a fin line at each number",
            circ
        ),
    }
}

/// The templates page (HTML, print it from a browser), or `None` when the
/// design has nothing to cut.
pub fn html(design: &Design) -> Option<String> {
    let mut items = Vec::new();
    #[allow(clippy::type_complexity)]
    let mut rings: Vec<((String, i64, i64), String, f64, f64, usize)> = Vec::new();
    for c in &design.components {
        match &c.geometry {
            Geometry::FinSet {
                count, shape, tab, ..
            } => {
                let outline = crate::viewer::fin_outline(shape);
                items.push(fin_item(&c.name, *count, &outline, *tab));
                if let Some(Geometry::Tube { outer_radius, .. }) =
                    c.parent.map(|p| &design.components[p].geometry)
                {
                    if *count > 1 && std::f64::consts::TAU * outer_radius * 1000.0 <= WIDTH {
                        items.push(guide_item(&c.name, *count, *outer_radius));
                    }
                }
            }
            Geometry::Ring {
                outer_radius,
                inner_radius,
            } if *outer_radius > 0.0 => {
                let key = (
                    c.kind.clone(),
                    (outer_radius * 1e5).round() as i64,
                    (inner_radius * 1e5).round() as i64,
                );
                match rings
                    .iter_mut()
                    .find(|r: &&mut (_, _, _, _, usize)| r.0 == key)
                {
                    Some(r) => r.4 += c.instances.max(1) as usize,
                    None => rings.push((
                        key,
                        c.name.clone(),
                        *outer_radius,
                        *inner_radius,
                        c.instances.max(1) as usize,
                    )),
                }
            }
            _ => {}
        }
    }
    for (key, name, ro, ri, n) in &rings {
        items.push(ring_item(name, &key.0, *ro, *ri, *n));
    }
    if items.is_empty() {
        return None;
    }
    // Shelf packing, left to right then down, onto pages.
    let mut pages: Vec<String> = vec![String::new()];
    let (mut x, mut y, mut row) = (0.0, 0.0, 0.0f64);
    for it in &items {
        let w =
            it.w.max((it.label.chars().count() as f64 * CHAR).min(WIDTH))
                .min(WIDTH);
        if x > 0.0 && x + w > WIDTH {
            x = 0.0;
            y += row + GAP;
            row = 0.0;
        }
        if y > 0.0 && y + it.h + LABEL > PAGE {
            pages.push(String::new());
            (x, y, row) = (0.0, 0.0, 0.0);
        }
        // Long labels wrap to a second line.
        let max = (w / CHAR) as usize;
        let (a, b) = match it
            .label
            .char_indices()
            .rfind(|(i, c)| *c == ' ' && *i <= max)
        {
            Some((i, _)) if it.label.chars().count() > max => (&it.label[..i], &it.label[i + 1..]),
            _ => (it.label.as_str(), ""),
        };
        let page = pages.last_mut().expect("one page");
        let _ = write!(
            page,
            "<g transform=\"translate({x:.2},{:.2})\">{}<text x=\"0\" y=\"{:.2}\" class=\"l\">{}</text><text x=\"0\" y=\"{:.2}\" class=\"l\">{}</text></g>",
            y + 22.0,
            it.body,
            it.h + 5.0,
            esc(a),
            it.h + 9.0,
            esc(b)
        );
        x += w + GAP;
        row = row.max(it.h + LABEL + if b.is_empty() { 0.0 } else { 4.0 });
    }
    let n = pages.len();
    let sheets: String = pages
        .iter()
        .enumerate()
        .map(|(i, body)| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="205mm" height="255mm" viewBox="-10 -10 205 255">
<text x="0" y="5" class="h">{} — building templates{}</text>
<text x="0" y="11" class="l">Print at 100 % (actual size). This bar is 100 mm (3.94 in) long: check it with a ruler before cutting.</text>
<path d="M0,15h100" stroke="#000" stroke-width=".6"/><path d="M0,13.5v3M100,13.5v3" stroke="#000" stroke-width=".4"/>
{body}
</svg>"##,
                esc(&design.name),
                if n > 1 { format!(", page {} of {n}", i + 1) } else { String::new() }
            )
        })
        .collect();
    Some(format!(
        r##"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>{} templates</title>
<style>@page {{ size: auto; margin: 6mm; }} body {{ margin: 0; }} svg {{ display: block; page-break-after: always; break-after: page; }}
.cut{{fill:none;stroke:#000;stroke-width:.3}}.root{{stroke:#f2551d;stroke-width:.5;stroke-dasharray:2 1.2}}.mark{{stroke:#777;stroke-width:.2}}.fin{{stroke:#f2551d;stroke-width:.4}}text{{font-family:Archivo,Helvetica,Arial,sans-serif;fill:#111}}.l{{font-size:3.2px}}.t{{font-size:3px}}.h{{font-size:5px;font-weight:600}}</style>
</head><body>
{sheets}
</body></html>
"##,
        esc(&design.name)
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn templates_hold_fins_rings_and_a_true_scale_bar() {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../validation/openrocket/examples/A simple model rocket.ork"
        );
        let d = crate::ork::read_file(std::path::Path::new(p)).unwrap();
        let s = super::html(&d).unwrap();
        assert!(s.contains("width=\"205mm\""));
        assert!(s.contains("Trapezoidal fin set: cut 3"));
        // Two identical rings: drawn once, cut 2.
        assert_eq!(s.matches("Centering ring: cut 2").count(), 1);
        assert!(s.contains("Engine block: cut 1"));
        // 25 mm tube: 78.5 mm round, 3 fin lines.
        assert!(s.contains("78.5 mm round"));
        // The fin is 76.2 mm long (sweep 25.4 + tip 50.8) and 30 mm tall.
        assert!(s.contains("76.20,0.00"));
    }
}
