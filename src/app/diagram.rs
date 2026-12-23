use super::*;

/// "Diagramma": the table and the tables linked to it by foreign keys.
/// Diagram boxes: width limits, the space before a column name (key mark), right padding, the
/// space between name and type, and the room around the title (icon and margins).
const DIAGRAM_MIN_W: f32 = 180.0;

const DIAGRAM_MAX_W: f32 = 480.0;

const DIAGRAM_KEY_W: f32 = 32.0;

const DIAGRAM_PAD_R: f32 = 10.0;

const DIAGRAM_GAP: f32 = 16.0;

const DIAGRAM_TITLE_PAD: f32 = 42.0;

/// The diagram shrinks to fit the panel when it opens, but not below this (then it scrolls).
const DIAGRAM_MIN_SCALE: f32 = 0.7;

/// A box wide enough for its title and every "key + name + space + type" row, measured with
/// the fonts they are drawn with, between DIAGRAM_MIN_W and DIAGRAM_MAX_W.
fn diagram_box_width(ui: &Ui, title: &str, cols: &[(String, bool, String)]) -> f32 {
    let measure = |t: &str, font: FontId| ui.ctx().fonts_mut(|f| f.layout_no_wrap(t.to_string(), font, Color32::WHITE).size().x);
    let mut w = measure(title, semibold(13.5)) + DIAGRAM_TITLE_PAD + 2.0;
    for (c, pk, ty) in cols {
        let name = measure(c, if *pk { semibold(12.5) } else { FontId::proportional(12.5) });
        let ty = if ty.is_empty() { 0.0 } else { measure(&ty.to_lowercase(), FontId::proportional(11.0)) + DIAGRAM_GAP };
        w = w.max(DIAGRAM_KEY_W + name + ty + DIAGRAM_PAD_R + 2.0);
    }
    w.ceil().clamp(DIAGRAM_MIN_W, DIAGRAM_MAX_W)
}

pub(super) fn diagram_view(ui: &mut Ui, p: &Palette, tab: &mut Tab, mongo: bool) {
    if mongo {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(t!("MongoDB non ha chiavi esterne tra le raccolte: il diagramma delle relazioni non si applica.")).color(p.weak));
        });
        return;
    }
    let m = match &tab.meta {
        Some(Ok(m)) => m.clone(),
        Some(Err(e)) => {
            ui.label(RichText::new(e).color(p.err));
            return;
        }
        None => {
            ui.spinner();
            return;
        }
    };
    let cols_of = |name: &str| -> Vec<(String, bool, String)> {
        if name == m.name {
            return m.columns.iter().map(|c| (c.name.clone(), c.pk, c.data_type.clone())).collect();
        }
        if let Some(t) = tab.related.get(name) {
            return t.columns.iter().map(|c| (c.name.clone(), c.pk, c.data_type.clone())).collect();
        }
        let mut v: Vec<(String, bool, String)> = Vec::new();
        for f in m.fks.iter().filter(|f| f.ref_table == name) {
            v.push((f.ref_column.clone(), true, String::new()));
        }
        for f in m.refs.iter().filter(|f| f.table == name) {
            v.push((f.column.clone(), false, String::new()));
        }
        v
    };
    let mut left: Vec<String> = m.refs.iter().map(|f| f.table.clone()).filter(|t| *t != m.name).collect();
    left.sort();
    left.dedup();
    let mut right: Vec<String> = m.fks.iter().map(|f| f.ref_table.clone()).filter(|t| *t != m.name).collect();
    right.sort();
    right.dedup();
    let (head_h, row_h, gap) = (28.0, 20.0, 24.0);
    let box_h = |n: usize| head_h + n as f32 * row_h + 8.0;
    let col_h = |list: &[String]| list.iter().map(|t| box_h(cols_of(t).len()) + gap).sum::<f32>();
    let main_cols = cols_of(&m.name);
    let height = col_h(&left).max(col_h(&right)).max(box_h(main_cols.len())) + 60.0;
    // each box as wide as its texts (measured), between the limits
    let widths: HashMap<String, f32> = left
        .iter()
        .chain(right.iter())
        .chain(std::iter::once(&m.name))
        .map(|t| (t.clone(), diagram_box_width(ui, t, &cols_of(t))))
        .collect();
    let col_w = |list: &[String]| list.iter().map(|t| widths[t]).fold(0.0_f32, f32::max);
    let (w_left, w_main, w_right) = (col_w(&left), widths[&m.name], col_w(&right));

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let linked = match left.len() + right.len() {
            1 => tf!("{nome} collegata a 1 tabella · le linee sono le chiavi esterne", nome = m.name),
            n => tf!("{nome} collegata a {n} tabelle · le linee sono le chiavi esterne", nome = m.name, n = n),
        };
        ui.label(RichText::new(linked).color(p.weak).small());
    });
    // the whole diagram in the panel when it opens: first shorter links (90 down to 40), then
    // everything smaller, down to DIAGRAM_MIN_SCALE (below it the area scrolls, texts stay legible)
    let room = ui.available_size() - vec2(16.0, 8.0);
    let links = (!left.is_empty()) as u8 as f32 + (!right.is_empty()) as u8 as f32;
    let link_gap = if links > 0.0 { ((room.x - 40.0 - w_left - w_main - w_right) / links).clamp(40.0, 90.0) } else { 90.0 };
    let x_main = if left.is_empty() { 0.0 } else { w_left + link_gap };
    let x_right = x_main + w_main + link_gap;
    let width = 40.0 + x_main + w_main + if right.is_empty() { 0.0 } else { link_gap + w_right };
    let s = (room.x / width).min(room.y / height).clamp(DIAGRAM_MIN_SCALE, 1.0);
    let (head_h, row_h, gap) = (head_h * s, row_h * s, gap * s);
    let k = |v: f32| v * s;
    egui::ScrollArea::both().id_salt(("diagram", tab.id)).auto_shrink(false).show(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(width, height) * s, Sense::hover());
        let painter = ui.painter_at(rect);
        let o = rect.min + vec2(20.0, 30.0) * s;
        let xs = [o.x, o.x + k(x_main), o.x + k(x_right)];
        let radius = CornerRadius::same(k(10.0).round() as u8);
        // (table, column) -> (left anchor, right anchor)
        let mut anchors: HashMap<(String, String), (egui::Pos2, egui::Pos2)> = HashMap::new();
        // texts cut with "…": (where, whole text), shown in a tooltip on hover
        let mut cut: Vec<(egui::Rect, String)> = Vec::new();
        let mut draw_box = |x: f32, y: f32, name: &str, main: bool| -> f32 {
            let cols = cols_of(name);
            let box_w = k(widths.get(name).copied().unwrap_or(DIAGRAM_MIN_W));
            let h = k(box_h(cols.len()));
            let r = egui::Rect::from_min_size(egui::pos2(x, y), vec2(box_w, h));
            painter.rect_filled(r.translate(vec2(0.0, k(3.0))), radius, Color32::from_black_alpha(18));
            painter.rect_filled(r, radius, p.surface);
            let head = egui::Rect::from_min_size(r.min, vec2(box_w, head_h));
            let head_col = if main { p.folder } else { p.accent_soft };
            painter.rect_filled(head, CornerRadius { nw: radius.nw, ne: radius.ne, sw: 0, se: 0 }, head_col);
            icons::paint(&painter, egui::Rect::from_center_size(head.left_center() + vec2(k(16.0), 0.0), Vec2::splat(k(14.0))), Icon::Table, p);
            let title_col = if main { Color32::WHITE } else { p.text };
            let title = crate::fit::fit(&painter, name, semibold(k(13.5)), title_col, box_w - k(DIAGRAM_TITLE_PAD), 1, false);
            let tpos = head.left_center() + vec2(k(30.0), -title.galley.size().y / 2.0);
            if title.cut {
                cut.push((egui::Rect::from_min_size(tpos, title.galley.size()), name.to_string()));
            }
            painter.galley(tpos, title.galley, title_col);
            painter.rect_stroke(r, radius, Stroke::new(1.2, if main { p.folder } else { p.accent.gamma_multiply(0.7) }), StrokeKind::Inside);
            for (i, (c, pk, ty)) in cols.iter().enumerate() {
                let cy = r.top() + head_h + k(4.0) + i as f32 * row_h + row_h / 2.0;
                if *pk {
                    painter.text(egui::pos2(r.left() + k(10.0), cy), egui::Align2::LEFT_CENTER, "PK", FontId::proportional(k(9.5)), p.folder);
                }
                // the type on the right, then the name in what is left, never under it
                let inner = box_w - k(DIAGRAM_KEY_W + DIAGRAM_PAD_R);
                let ty_text = ty.to_lowercase();
                let ty_fit = crate::fit::fit(&painter, &ty_text, FontId::proportional(k(11.0)), p.weak, (inner * 0.45).max(k(40.0)), 1, false);
                let ty_w = if ty_text.is_empty() { 0.0 } else { ty_fit.galley.size().x + k(DIAGRAM_GAP) };
                let font = if *pk { semibold(k(12.5)) } else { FontId::proportional(k(12.5)) };
                let name_fit = crate::fit::fit(&painter, c, font, p.text, (inner - ty_w).max(k(20.0)), 1, false);
                let npos = egui::pos2(r.left() + k(DIAGRAM_KEY_W), cy - name_fit.galley.size().y / 2.0);
                let tpos = egui::pos2(r.right() - k(DIAGRAM_PAD_R) - ty_fit.galley.size().x, cy - ty_fit.galley.size().y / 2.0);
                if name_fit.cut {
                    cut.push((egui::Rect::from_min_size(npos, name_fit.galley.size()), c.clone()));
                }
                if ty_fit.cut {
                    cut.push((egui::Rect::from_min_size(tpos, ty_fit.galley.size()), ty_text.clone()));
                }
                painter.galley(npos, name_fit.galley, p.text);
                if !ty_text.is_empty() {
                    painter.galley(tpos, ty_fit.galley, p.weak);
                }
                anchors.insert((name.to_string(), c.clone()), (egui::pos2(r.left(), cy), egui::pos2(r.right(), cy)));
            }
            h
        };
        let mut y = o.y;
        for t in &left {
            y += draw_box(xs[0], y, t, false) + gap;
        }
        draw_box(xs[1], o.y, &m.name, true);
        let mut y = o.y;
        for t in &right {
            y += draw_box(xs[2], y, t, false) + gap;
        }
        for (i, (r, full)) in cut.iter().enumerate() {
            ui.interact(*r, ui.id().with(("diagram-cut", i)), Sense::hover()).on_hover_text(full);
        }
        let stroke = Stroke::new(1.5, p.accent.gamma_multiply(0.8));
        let mut link = |a: egui::Pos2, b: egui::Pos2| {
            let dx = (b.x - a.x).abs() * 0.45;
            let shape = egui::epaint::CubicBezierShape::from_points_stroke([a, a + vec2(dx, 0.0), b - vec2(dx, 0.0), b], false, Color32::TRANSPARENT, stroke);
            painter.add(shape);
            painter.circle_filled(a, k(4.0), p.accent);
            painter.circle_stroke(b, k(4.0), stroke);
        };
        for f in &m.fks {
            let a = anchors.get(&(m.name.clone(), f.column.clone())).map(|x| x.1);
            let b = anchors.get(&(f.ref_table.clone(), f.ref_column.clone())).map(|x| x.0);
            if let (Some(a), Some(b)) = (a, b) {
                link(a, b);
            }
        }
        for f in &m.refs {
            let a = anchors.get(&(f.table.clone(), f.column.clone())).map(|x| x.1);
            let b = anchors.get(&(m.name.clone(), f.ref_column.clone())).map(|x| x.0);
            if let (Some(a), Some(b)) = (a, b) {
                link(a, b);
            }
        }
    });
}
