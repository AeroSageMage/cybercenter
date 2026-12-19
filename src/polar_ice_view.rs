use crate::{
    holo::{self, kitty},
    polar_ice_ctrl::{IceCtrl, Pick},
    polar_ice_data::{DATES, Extent, IceCell, maps, series},
    polar_ice_gpu as gpu,
    scenes::SceneState,
    theme::{self, AMBER, BAR, MINT, MUTED, TEAL, bold, fg, right, row, write},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

pub(crate) const URL: &str = "https://nsidc.org/data/g02135/versions/4";
const HINT: &str =
    " A/D Map Date   W/S Day   +/- Two Weeks   V Anomaly   F Sep 16 Difference   T Tour/Lock";

fn control(st: &SceneState) -> IceCtrl {
    st.tracking.map(|t| t.polar_ice).unwrap_or_default()
}
fn area(r: Rect) -> Option<Rect> {
    (r.width >= 76 && r.height >= 27).then(|| Rect::new(r.x, r.y + 2, r.width, r.height - 3))
}

pub(crate) fn pick(r: Rect, x: u16, y: u16, st: &SceneState) -> Option<Pick> {
    let a = area(r)?;
    if !a.contains((x, y).into())
        || st.ascii
        || st.reduced_color
        || !kitty::runtime_caps().enabled()
    {
        return None;
    }
    let l = control(st);
    let p = (
        (f32::from(x - a.x) + 0.5) / f32::from(a.width),
        (f32::from(y - a.y) + 0.5) / f32::from(a.height),
    );
    plot_pick(l, p).or_else(|| map_pick(l, p))
}

fn plot_pick(l: IceCtrl, p: (f32, f32)) -> Option<Pick> {
    if !(gpu::LEFT..=gpu::RIGHT).contains(&p.0)
        || !gpu::PLOTS.into_iter().any(|[t, b]| (t..=b).contains(&p.1))
    {
        return None;
    }
    let (i, len) = l.year_range();
    Some(Pick::Day(
        i + (((p.0 - gpu::LEFT) / (gpu::RIGHT - gpu::LEFT)) * (len - 1) as f32).round() as usize,
    ))
}

fn map_pick(l: IceCtrl, p: (f32, f32)) -> Option<Pick> {
    for (hem, m) in maps(l.frame).iter().enumerate() {
        let (u, v) = gpu::plane(hem, p);
        if (0. ..1.).contains(&u) && (0. ..1.).contains(&v) {
            return Some(Pick::Cell(
                hem,
                (u * m.width as f32) as usize,
                (v * m.height as f32) as usize,
            ));
        }
    }
    None
}

fn cell(c: IceCell) -> String {
    match c {
        IceCell::Ocean => "OPEN WATER".into(),
        IceCell::BelowThreshold => "BELOW 15% RELIABILITY".into(),
        IceCell::Concentration(v) => format!("{:.1}% CONCENTRATION", f32::from(v) / 10.),
        IceCell::Land => "LAND".into(),
        IceCell::Coast => "COAST MASK".into(),
        IceCell::PoleHole => "POLE HOLE / NOT OBSERVED".into(),
        IceCell::Missing => "NOT REPORTED".into(),
    }
}

fn read_cell(l: IceCtrl) -> Option<String> {
    let (p, x, y) = l.cell?;
    let m = &maps(l.frame)[p];
    let tag = if p == 0 { "NORTH" } else { "SOUTH" };
    let e = m.origin_m.0 + x as i32 * 25_000 + 12_500;
    let n = m.origin_m.1 - y as i32 * 25_000 - 12_500;
    let details = if l.delta {
        let a = cell(maps(1)[p].cell(x, y)?);
        let b = cell(maps(2)[p].cell(x, y)?);
        format!("2012 {a} | 2023 {b}")
    } else {
        cell(m.cell(x, y)?)
    };
    Some(format!(
        "{tag} GRID {x:03}/{y:03} | {details} | EPSG {} E {e} N {n} m",
        m.epsg
    ))
}

fn val(v: Option<f32>) -> String {
    v.map_or_else(|| "NOT REPORTED".into(), |v| format!("{v:.3}"))
}
fn reading(tag: &str, r: Extent, anomaly: bool) -> String {
    let value = val(r.extent_mkm2);
    let missing = val(r.missing_mkm2);
    let detail = if anomaly {
        let d = r.extent_mkm2.zip(r.median_mkm2).map(|(a, b)| a - b);
        format!(" VS MEDIAN {} (n={})", val(d), r.clim_n)
    } else {
        String::new()
    };
    format!("{tag} {value}  /  MISSING {missing}{detail}")
}

fn at(buf: &mut Buffer, a: Rect, x: f32, y: f32, text: &str, style: Style) {
    let (x, y) = (
        (x * f32::from(a.width)) as u16,
        (y * f32::from(a.height)) as u16,
    );
    if x < a.width && y < a.height {
        write(
            buf,
            Rect::new(a.x + x, a.y + y, a.width - x, 1),
            text,
            style,
        );
    }
}
fn map_label(l: IceCtrl) -> String {
    if l.delta {
        "MAP  SEP 16: 2023 MINUS 2012 | VALID CELLS ONLY".into()
    } else {
        format!("MAP  {} | CONCENTRATION / 25 km GRID", DATES[l.frame])
    }
}
fn scale_labels(buf: &mut Buffer, a: Rect, anomaly: bool) {
    for (hem, [top, bottom]) in gpu::PLOTS.into_iter().enumerate() {
        let (lo, hi) = gpu::plot_limits(hem, anomaly);
        at(
            buf,
            a,
            0.058,
            top + (bottom - top) * 0.12,
            &hi.to_string(),
            fg(MUTED),
        );
        at(
            buf,
            a,
            0.058,
            bottom - (bottom - top) * 0.10,
            &lo.to_string(),
            fg(MUTED),
        );
    }
}

fn labels(buf: &mut Buffer, a: Rect, l: IceCtrl, tick: u64) {
    at(buf, a, 0.065, 0.048, "ARCTIC  /  EPSG 3411", bold(MINT));
    at(buf, a, 0.535, 0.048, "ANTARCTIC  /  EPSG 3412", bold(AMBER));
    let hint = if l.delta {
        "MINT: GAIN | AMBER: LOSS | HATCH: NO VALID PAIR"
    } else {
        "0 TO 100% | 15% ICE THRESHOLD | HATCH: POLE HOLE / MISSING"
    };
    at(buf, a, 0.06, 0.611, hint, fg(MUTED));
    let s =
        read_cell(l).unwrap_or_else(|| "CLICK A GRID CELL TO INSPECT THE ORIGINAL VALUE".into());
    at(buf, a, 0.06, 0.654, &s, fg(TEAL));
    let d = series()[l.day(tick)];
    let header = if l.anomaly {
        "VS CALENDAR MEDIAN"
    } else {
        "EXTENT"
    };
    let n = format!(
        "{header} · {} | {} | MILLION km²",
        d.date,
        reading("N", d.readings[0], l.anomaly)
    );
    at(buf, a, 0.06, 0.701, &n, bold(MINT));
    let s = format!(
        "{} | OBSERVED 1981–2010 CALENDAR-DAY 10th–90th BAND",
        reading("S", d.readings[1], l.anomaly)
    );
    at(buf, a, 0.06, 0.856, &s, bold(AMBER));
    scale_labels(buf, a, l.anomaly);
}

fn compact(buf: &mut Buffer, r: Rect, l: IceCtrl, tick: u64) {
    let d = series()[l.day(tick)];
    write(
        buf,
        row(r, 2),
        &format!(" {} | MILLION SQ KM", d.date),
        fg(TEAL),
    );
    write(
        buf,
        row(r, 3),
        &format!(" {}", reading("N", d.readings[0], l.anomaly)),
        bold(MINT),
    );
    write(
        buf,
        row(r, 4),
        &format!(" {}", reading("S", d.readings[1], l.anomaly)),
        bold(AMBER),
    );
    if let Some(c) = read_cell(l) {
        write(buf, row(r, 5), &format!(" {c}"), fg(MUTED));
    } else if r.height >= 6 {
        write(
            buf,
            row(r, 5),
            " A/D Map Date  W/S Day  V Anomaly  T Tour/Lock",
            fg(MUTED),
        );
    }
}

pub(crate) fn render(buf: &mut Buffer, r: Rect, st: &SceneState) {
    let l = control(st);
    let head = row(r, 0);
    theme::fill(buf, head, BAR);
    write(buf, head, " POLAR ICE / NOAA NSIDC v4", bold(TEAL));
    if r.width >= 35 {
        right(
            buf,
            head,
            if l.touring() { "[TOUR]" } else { "[LOCK]" },
            bold(MINT),
        );
    }
    write(buf, row(r, 1), &format!(" {}", map_label(l)), fg(MUTED));
    let Some(a) = area(r) else {
        compact(buf, r, l, st.tick);
        return;
    };
    let pal = theme::pal();
    let (hem, x, y) = l.cell.unwrap_or((2, 0, 0));
    let sig = holo::sig_hash(&[
        0x504F_4C41_5249,
        l.frame as u64,
        l.day(st.tick) as u64,
        (hem * 1_000_000 + x * 1000 + y) as u64,
        u64::from(l.delta),
        u64::from(l.anomaly),
        u64::from(holo::palette_hash(pal)),
    ]);
    if !st.ascii
        && !st.reduced_color
        && kitty::render_panel_raw(a, sig, |f| gpu::draw(f, &pal, l, st.tick))
    {
        holo::register_rect(a);
        labels(buf, a, l, st.tick);
    } else {
        compact(buf, r, l, st.tick);
    }
    write(buf, row(r, r.height - 1), HINT, fg(MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::WidgetOp;

    #[test]
    fn chart_ticks_leave_clear_rows_for_both_headers() {
        for h in 24..150 {
            let rank = |y: f32| (y * h as f32) as u16;
            let [[nt, nb], [st, _]] = gpu::PLOTS;
            assert!(rank(0.701) < rank(nt + (nb - nt) * 0.12));
            assert!(rank(nb - (nb - nt) * 0.10) < rank(0.856));
            assert!(rank(0.856) < rank(st));
        }
    }

    #[test]
    fn linked_days_and_map_cell_picks_keep_independent_coordinates() {
        let mut l = IceCtrl::default();
        let d = series()[l.day(0)].date;
        assert_eq!(d, "2023-05-01");
        let [_, south] = maps(0);
        let p = gpu::plate(1, 0.52, 0.46);
        assert_eq!(
            map_pick(l, p),
            Some(Pick::Cell(
                1,
                (south.width as f32 * 0.52) as usize,
                (south.height as f32 * 0.46) as usize
            ))
        );
        l.action(0, WidgetOp::Tour);
        assert_eq!(series()[l.day(10)].date, "2023-05-02");
        l.action(10, WidgetOp::Tour);
        assert_eq!(l.day(10), l.day(200));
        l.action(200, WidgetOp::Tab(1));
        assert_eq!(series()[l.day(200)].date, "2012-09-16");
        l.action(200, WidgetOp::Verb);
        assert!(l.delta);
        let cursor = plot_pick(l, ((gpu::LEFT + gpu::RIGHT) / 2., 0.78)).unwrap();
        l.pick(cursor, 200);
        assert!(series()[l.day(200)].date.starts_with("2012-"));
    }
}
