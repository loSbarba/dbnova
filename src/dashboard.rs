//! A connection's live dashboard: server sessions,
//! transactions (MongoDB: operations) per second and block I/O (MongoDB: network), drawn as
//! line charts that move every second.

use crate::db::Stats;
use crate::theme::{Palette, semibold};
use egui::{Align2, Color32, CornerRadius, FontId, Margin, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::{HashMap, VecDeque};

/// Samples kept (and points drawn): two minutes at one per second.
const KEEP: usize = 120;

pub struct Dash {
    pub conn: u64,
    pub name: String,
    pub mongo: bool,
    pub samples: VecDeque<(f64, HashMap<String, f64>)>,
    pub waiting: bool,
    pub last: f64,
    pub error: Option<String>,
    pub paused: bool,
    /// seconds between two readings
    pub interval: f64,
}

impl Dash {
    pub fn new(conn: u64, name: String, mongo: bool) -> Dash {
        Dash { conn, name, mongo, samples: VecDeque::new(), waiting: false, last: f64::MIN, error: None, paused: false, interval: 1.0 }
    }

    /// Time to ask the server again.
    pub fn due(&self, now: f64) -> bool {
        !self.paused && !self.waiting && now - self.last >= self.interval
    }

    pub fn push(&mut self, t: f64, stats: Stats) {
        let mut m: HashMap<String, f64> = stats.into_iter().collect();
        if !m.contains_key("tx_total") {
            if let (Some(c), Some(r)) = (m.get("tx_commit").copied(), m.get("tx_rollback").copied()) {
                m.insert("tx_total".into(), c + r);
            }
        }
        self.samples.push_back((t, m));
        while self.samples.len() > KEEP + 1 {
            self.samples.pop_front();
        }
    }

    /// The points of one line: values as read, or (for running totals) per second.
    fn series(&self, key: &str, rate: bool, scale: f64) -> Vec<f64> {
        let vals: Vec<(f64, f64)> = self.samples.iter().filter_map(|(t, m)| m.get(key).map(|v| (*t, *v))).collect();
        if !rate {
            return vals.iter().map(|v| v.1 * scale).collect();
        }
        vals.windows(2)
            .map(|w| {
                let dt = (w[1].0 - w[0].0).max(0.001);
                ((w[1].1 - w[0].1) / dt).max(0.0) * scale
            })
            .collect()
    }
}

struct Line {
    label: &'static str,
    key: &'static str,
    color: Color32,
}

struct Chart {
    title: &'static str,
    /// running totals shown per second
    rate: bool,
    scale: f64,
    lines: Vec<Line>,
}

const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const ORANGE: Color32 = Color32::from_rgb(249, 115, 22);
const BLUE: Color32 = Color32::from_rgb(59, 130, 246);
const PURPLE: Color32 = Color32::from_rgb(168, 85, 247);
const RED: Color32 = Color32::from_rgb(239, 68, 68);
const TEAL: Color32 = Color32::from_rgb(20, 184, 166);

fn charts(mongo: bool) -> Vec<Chart> {
    let l = |label, key, color| Line { label, key, color };
    if mongo {
        vec![
            Chart {
                title: t!("Connessioni"),
                rate: false,
                scale: 1.0,
                lines: vec![l(t!("Attive"), "sessions_active", GREEN), l(t!("Inattive"), "sessions_idle", ORANGE), l(t!("Totali"), "sessions_total", BLUE)],
            },
            Chart {
                title: t!("Operazioni al secondo"),
                rate: true,
                scale: 1.0,
                lines: vec![
                    l("Query", "op_query", BLUE),
                    l("Insert", "op_insert", GREEN),
                    l("Update", "op_update", ORANGE),
                    l("Delete", "op_delete", RED),
                    l(t!("Comandi"), "op_command", PURPLE),
                ],
            },
            Chart { title: t!("Rete (KB al secondo)"), rate: true, scale: 1.0 / 1024.0, lines: vec![l(t!("Ricevuti"), "net_in", TEAL), l(t!("Inviati"), "net_out", PURPLE)] },
        ]
    } else {
        vec![
            Chart {
                title: t!("Sessioni del server"),
                rate: false,
                scale: 1.0,
                lines: vec![l(t!("Attive"), "sessions_active", GREEN), l(t!("Inattive"), "sessions_idle", ORANGE), l(t!("Totali"), "sessions_total", BLUE)],
            },
            Chart {
                title: t!("Transazioni al secondo"),
                rate: true,
                scale: 1.0,
                lines: vec![l(t!("Totali"), "tx_total", BLUE), l("Commit", "tx_commit", GREEN), l("Rollback", "tx_rollback", RED)],
            },
            Chart { title: t!("I/O dei blocchi al secondo"), rate: true, scale: 1.0, lines: vec![l(t!("Letture da disco"), "io_read", ORANGE), l(t!("Letture in cache"), "io_hit", TEAL)] },
        ]
    }
}

pub fn fmt(v: f64) -> String {
    let a = v.abs();
    if a >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if a >= 10_000.0 {
        format!("{:.0}k", v / 1000.0)
    } else if a >= 1000.0 {
        format!("{:.1}k", v / 1000.0)
    } else if (v - v.round()).abs() < 1e-9 {
        format!("{v:.0}")
    } else if a >= 10.0 {
        format!("{v:.0}")
    } else if a < 1.0 {
        format!("{v:.2}").trim_end_matches('0').to_string()
    } else {
        format!("{v:.1}")
    }
}

/// A round top for the y axis whose quarters are round too (1, 2, 4 or 8 times a power of ten).
pub fn nice_max(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return 1.0;
    }
    let v = v * 1.1;
    let p = 10f64.powf(v.log10().floor());
    for m in [1.0, 2.0, 4.0, 8.0, 10.0] {
        if v <= m * p {
            return m * p;
        }
    }
    10.0 * p
}

fn chart(ui: &mut Ui, p: &Palette, d: &Dash, c: &Chart, idx: usize) {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(c.title).font(semibold(13.5)).color(p.text));
            let data: Vec<(&Line, Vec<f64>)> = c.lines.iter().map(|l| (l, d.series(l.key, c.rate, c.scale))).filter(|(_, v)| !v.is_empty()).collect();
            // legend: one painted item per line, wrapping inside the card
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 2.0);
                for (l, v) in &data {
                    let name = ui.painter().layout_no_wrap(l.label.to_string(), FontId::proportional(11.5), p.weak);
                    let val = ui.painter().layout_no_wrap(v.last().map(|x| fmt(*x)).unwrap_or_default(), semibold(11.5), p.text);
                    let w = 12.0 + name.size().x + 4.0 + val.size().x;
                    let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                    ui.painter().circle_filled(pos2(r.left() + 4.0, r.center().y), 4.0, l.color);
                    let y = r.center().y - name.size().y / 2.0;
                    let vx = r.left() + 12.0 + name.size().x + 4.0;
                    ui.painter().galley(pos2(r.left() + 12.0, y), name, p.weak);
                    ui.painter().galley(pos2(vx, y), val, p.text);
                }
            });
            let h = (ui.available_height() - 4.0).max(70.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            let painter = ui.painter_at(rect);
            let plot = egui::Rect::from_min_max(pos2(rect.left() + 34.0, rect.top() + 6.0), pos2(rect.right() - 6.0, rect.bottom() - 14.0));
            let top = nice_max(data.iter().flat_map(|(_, v)| v.iter().copied()).fold(0.0, f64::max));
            // grid and y labels
            for i in 0..=4 {
                let y = plot.bottom() - plot.height() * i as f32 / 4.0;
                painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0, p.border.gamma_multiply(if i == 0 { 1.0 } else { 0.6 })));
                painter.text(pos2(plot.left() - 4.0, y), Align2::RIGHT_CENTER, fmt(top * i as f64 / 4.0), FontId::proportional(10.0), p.weak);
            }
            let span = KEEP as f32 * d.interval as f32;
            painter.text(pos2(plot.left(), rect.bottom() - 2.0), Align2::LEFT_BOTTOM, format!("-{}s", span as i32), FontId::proportional(10.0), p.weak);
            painter.text(pos2(plot.right(), rect.bottom() - 2.0), Align2::RIGHT_BOTTOM, t!("ora"), FontId::proportional(10.0), p.weak);
            if data.is_empty() || data.iter().all(|(_, v)| v.len() < 2) {
                let msg = if d.error.is_some() { t!("Nessun dato") } else { t!("In attesa dei dati…") };
                painter.text(plot.center(), Align2::CENTER_CENTER, msg, FontId::proportional(12.0), p.weak);
            }
            let step = plot.width() / (KEEP - 1) as f32;
            for (l, v) in &data {
                let n = v.len();
                let pts: Vec<egui::Pos2> = v
                    .iter()
                    .enumerate()
                    .map(|(i, x)| pos2(plot.right() - (n - 1 - i) as f32 * step, plot.bottom() - (*x / top) as f32 * plot.height()))
                    .filter(|q| q.x >= plot.left() - 0.5)
                    .collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(pts, Stroke::new(2.0, l.color)));
                } else if let Some(q) = pts.first() {
                    painter.circle_filled(*q, 2.5, l.color);
                }
            }
            // hover: the values at that moment
            if let Some(hp) = resp.hover_pos().filter(|h| plot.contains(*h)) {
                let back = ((plot.right() - hp.x) / step).round() as usize;
                painter.line_segment([pos2(hp.x, plot.top()), pos2(hp.x, plot.bottom())], Stroke::new(1.0, p.weak.gamma_multiply(0.6)));
                let lines: Vec<String> = data
                    .iter()
                    .filter_map(|(l, v)| v.len().checked_sub(1 + back).map(|i| format!("{}: {}", l.label, fmt(v[i]))))
                    .collect();
                if !lines.is_empty() {
                    resp.on_hover_text(format!("{}\n{}", tf!("{n} s fa", n = (back as f64 * d.interval).round()), lines.join("\n")));
                }
            }
            let _ = idx;
        });
}

/// Draws the dashboard. Returns true when the person closes it.
pub fn show(ui: &mut Ui, p: &Palette, d: &mut Dash) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Dashboard · {}", d.name)).font(semibold(14.5)).color(p.text));
        ui.add_space(6.0);
        if let Some(e) = &d.error {
            let short: String = e.lines().next().unwrap_or("").chars().take(120).collect();
            ui.label(RichText::new(format!("⚠ {short}")).small().color(p.err));
        } else if d.paused {
            ui.label(RichText::new(t!("● in pausa")).small().color(p.weak));
        } else {
            ui.label(RichText::new(t!("● dal vivo")).small().color(p.ok));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(t!("Chiudi")).on_hover_text(t!("Chiudi la dashboard")).clicked() {
                close = true;
            }
            let label = if d.paused { t!("Riprendi") } else { t!("Pausa") };
            if ui.button(label).clicked() {
                d.paused = !d.paused;
                if !d.paused {
                    d.error = None;
                }
            }
            egui::ComboBox::from_id_salt("dash-interval").width(70.0).selected_text(tf!("ogni {n} s", n = d.interval)).show_ui(ui, |ui| {
                for s in [1.0, 2.0, 5.0, 10.0] {
                    ui.selectable_value(&mut d.interval, s, tf!("ogni {n} s", n = s as u32));
                }
            });
        });
    });
    ui.add_space(4.0);
    let list = charts(d.mongo);
    ui.columns(list.len(), |cols| {
        for (i, (c, col)) in list.iter().zip(cols.iter_mut()).enumerate() {
            chart(col, p, d, c, i);
        }
    });
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_totals_become_rates() {
        let mut d = Dash::new(1, "x".into(), false);
        d.push(0.0, vec![("tx_commit".into(), 100.0), ("tx_rollback".into(), 0.0), ("sessions_total".into(), 3.0)]);
        d.push(2.0, vec![("tx_commit".into(), 120.0), ("tx_rollback".into(), 2.0), ("sessions_total".into(), 4.0)]);
        assert_eq!(d.series("tx_commit", true, 1.0), vec![10.0]);
        assert_eq!(d.series("tx_total", true, 1.0), vec![11.0]);
        assert_eq!(d.series("sessions_total", false, 1.0), vec![3.0, 4.0]);
        // a server restart (totals going down) never shows a negative rate
        d.push(3.0, vec![("tx_commit".into(), 5.0), ("tx_rollback".into(), 0.0)]);
        assert_eq!(d.series("tx_commit", true, 1.0).last(), Some(&0.0));
    }

    #[test]
    fn axis_and_numbers() {
        assert_eq!(nice_max(0.0), 1.0);
        assert_eq!(nice_max(7.0), 8.0);
        assert_eq!(nice_max(30.0), 40.0);
        assert_eq!(nice_max(130.0), 200.0);
        assert_eq!(fmt(15200.0), "15k");
        assert_eq!(fmt(3.0), "3");
        assert_eq!(fmt(2.24), "2.2");
        assert_eq!(fmt(0.25), "0.25");
        assert_eq!(fmt(0.5), "0.5");
    }
}
