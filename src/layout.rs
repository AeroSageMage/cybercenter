use crate::keymap::Dir;
use ratatui::layout::Rect;

#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DeskLayout {
    #[default]
    ControlDesk,
    CommandGrid,
    DualScope,
    Cinema,
}

impl DeskLayout {
    pub fn next(self) -> Self {
        match self {
            Self::ControlDesk => Self::CommandGrid,
            Self::CommandGrid => Self::DualScope,
            Self::DualScope => Self::Cinema,
            Self::Cinema => Self::ControlDesk,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ControlDesk => "Control Desk",
            Self::CommandGrid => "Command Grid",
            Self::DualScope => "Dual Scope",
            Self::Cinema => "Cinema",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::ControlDesk => "DESK",
            Self::CommandGrid => "GRID",
            Self::DualScope => "DUAL",
            Self::Cinema => "CINE",
        }
    }
}

/// Which spatial element carries the highlight cursor in Mainframe mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum DeskZone {
    Rail,
    Pane(usize),
}

impl Default for DeskZone {
    fn default() -> Self {
        Self::Pane(0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PaneSlot {
    pub index: usize,
    pub rect: Rect,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum HitTarget {
    Pane(usize),
    RailSlot(usize),
    LayoutPill,
    ThemePill,
    ScopeTab(u8),
    TelemetryTab(u8),
    PlasmaTab(u8),
    StarfieldTab(u8),
    MatrixTab(u8),
    AirProjTab(u8),
    OpsecTab(u8),
    OpsecStrike,
    GlobalThreatTab(u8),
    SeismicTab(u8),
    RadarTab(u8),
    RadarProjTab(u8),
    FlightSearch,
    ToggleTour,
    SelectTrackItem(u16),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HitRegion {
    pub rect: Rect,
    pub target: HitTarget,
}

#[derive(Clone, Debug)]
pub struct HitMap {
    pub regions: [Option<HitRegion>; 128],
    pub focused_inner: Option<Rect>,
}

impl Default for HitMap {
    fn default() -> Self {
        Self {
            regions: [None; 128],
            focused_inner: None,
        }
    }
}

impl HitMap {
    pub fn clear(&mut self) {
        self.regions = [None; 128];
        self.focused_inner = None;
    }

    pub fn push(&mut self, rect: Rect, target: HitTarget) -> bool {
        let Some(slot) = self.regions.iter_mut().find(|region| region.is_none()) else {
            return false;
        };
        *slot = Some(HitRegion { rect, target });
        true
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<HitTarget> {
        self.regions
            .iter()
            .rev()
            .flatten()
            .find(|region| contains(region.rect, col, row))
            .map(|region| region.target)
    }

    pub fn len(&self) -> usize {
        self.regions.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LayoutPlan {
    pub mode: DeskLayout,
    pub rail: Option<Rect>,
    pub panes: [Option<PaneSlot>; 6],
    pub pane_count: usize,
    pub page_start: usize,
    pub page_len: usize,
}

impl LayoutPlan {
    pub fn panes_slice(&self) -> &[Option<PaneSlot>] {
        let end = self.pane_count.min(self.panes.len());
        &self.panes[..end]
    }

    pub fn slot_for_widget(&self, widget_index: usize) -> Option<usize> {
        self.panes_slice()
            .iter()
            .enumerate()
            .find_map(|(slot, p)| p.filter(|s| s.index == widget_index).map(|_| slot))
    }
}

/// Pure desk body geometry given full terminal `area` and top-bar `header_height`.
pub fn body_rect(area: Rect, header_height: u16) -> Rect {
    if area.width < 20 || area.height < 8 {
        return area;
    }
    let pad = u16::from(area.width >= 64);
    Rect::new(
        area.x + pad,
        area.y + header_height,
        area.width.saturating_sub(pad * 2),
        area.height.saturating_sub(header_height + 2),
    )
}

/// Number of enabled channels belonging to a single page of `mode` inside `body`.
pub fn page_size(mode: DeskLayout, body: Rect, capacity: usize) -> usize {
    match mode {
        DeskLayout::ControlDesk => capacity.max(1),
        DeskLayout::CommandGrid => {
            let (cols, rows) = grid_shape(body);
            (cols * rows) as usize
        }
        DeskLayout::DualScope => 2,
        DeskLayout::Cinema => 1,
    }
}

/// Picks default ControlDesk side pins from `page` excluding `hero`, preserving the classic
/// 16-channel Control Wall composition when present.
pub fn default_desk_pins(page: &[usize], hero: usize) -> [Option<usize>; 5] {
    let order: &[usize] = match page.len() {
        16 => &[11, 15, 0, 6, 4, 9],
        14.. => &[9, 13, 0, 5, 3, 8],
        13 => &[8, 12, 0, 5, 3, 9],
        _ => &[8, 9, 0, 5, 3, 7],
    };
    let mut out = [None; 5];
    let mut n = 0usize;
    for &pos in order {
        if let Some(&idx) = page.get(pos) {
            push_unique_pin(&mut out, &mut n, idx, hero);
        }
    }
    for &idx in page {
        push_unique_pin(&mut out, &mut n, idx, hero);
    }
    out
}

fn push_unique_pin(out: &mut [Option<usize>; 5], n: &mut usize, idx: usize, hero: usize) {
    if *n < out.len() && idx != hero && !out[..*n].contains(&Some(idx)) {
        out[*n] = Some(idx);
        *n += 1;
    }
}

/// Sanitizes existing `pins` against `page` and `hero`, keeping valid pins in place and filling
/// empty slots with remaining page channels in order.
pub fn sync_desk_pins(pins: [Option<usize>; 5], page: &[usize], hero: usize) -> [Option<usize>; 5] {
    let mut out = [None; 5];
    for (slot, candidate) in pins.into_iter().enumerate() {
        if let Some(idx) = candidate
            && idx != hero
            && page.contains(&idx)
            && !out.contains(&Some(idx))
        {
            out[slot] = Some(idx);
        }
    }
    let fallback = default_desk_pins(page, hero);
    for slot_idx in 0..5 {
        if out[slot_idx].is_none() {
            let next = fallback
                .into_iter()
                .flatten()
                .chain(page.iter().copied())
                .find(|&idx| idx != hero && !out.contains(&Some(idx)));
            out[slot_idx] = next;
        }
    }
    out
}

/// Solves anchored pane geometry over `enabled` widget indices.
pub fn solve_anchored(
    mode: DeskLayout,
    body: Rect,
    enabled: &[usize],
    selected: usize,
    desk_hero: usize,
    desk_pins: [Option<usize>; 5],
    capacity: usize,
) -> LayoutPlan {
    let mut plan = LayoutPlan {
        mode,
        ..LayoutPlan::default()
    };
    if enabled.is_empty() {
        return plan;
    }
    if let [index] = enabled {
        plan.page_len = 1;
        add_pane_raw(&mut plan, *index, body, true);
        return plan;
    }
    let n = page_size(mode, body, capacity);
    let anchor = if mode == DeskLayout::ControlDesk {
        desk_hero
    } else {
        selected
    };
    let pos = enabled.iter().position(|&i| i == anchor).unwrap_or(0);
    let page_start = (pos / n) * n;
    let page = &enabled[page_start..(page_start + n).min(enabled.len())];
    plan.page_start = page_start;
    plan.page_len = page.len();
    match mode {
        DeskLayout::ControlDesk => {
            let hero = if page.contains(&desk_hero) {
                desk_hero
            } else {
                page[0]
            };
            let pins = sync_desk_pins(desk_pins, page, hero);
            control_desk_anchored(&mut plan, body, hero, pins, capacity);
        }
        DeskLayout::CommandGrid => command_grid_anchored(&mut plan, body, page, selected),
        DeskLayout::DualScope => dual_scope_anchored(&mut plan, body, page, selected),
        DeskLayout::Cinema => {
            let idx = if enabled.contains(&selected) {
                selected
            } else {
                enabled[0]
            };
            add_pane_raw(&mut plan, idx, body, true);
        }
    }
    plan
}

/// Legacy compatibility entry point for tests calling positional `solve(...)`.
pub fn solve(
    mode: DeskLayout,
    body: Rect,
    selected: usize,
    _secondary: usize,
    widget_count: usize,
    capacity: usize,
) -> LayoutPlan {
    let enabled: Vec<usize> = (0..widget_count).collect();
    let sel = if widget_count == 0 {
        0
    } else {
        selected % widget_count
    };
    let pins = default_desk_pins(&enabled[..widget_count.min(capacity.max(1))], sel);
    solve_anchored(mode, body, &enabled, sel, sel, pins, capacity)
}

fn control_desk_anchored(
    plan: &mut LayoutPlan,
    body: Rect,
    hero: usize,
    pins: [Option<usize>; 5],
    capacity: usize,
) {
    if capacity < 6 {
        add_pane_raw(plan, hero, body, true);
        return;
    }
    let rail_width = control_rail_width(body.width);
    plan.rail = Some(Rect::new(body.x, body.y, rail_width, body.height));
    let gap = u16::from(rail_width < body.width);
    let work = Rect::new(
        body.x.saturating_add(rail_width).saturating_add(gap),
        body.y,
        body.width.saturating_sub(rail_width).saturating_sub(gap),
        body.height,
    );
    if capacity >= 12 && plan.page_len >= 6 {
        control_twelve(plan, work, hero, pins);
    } else if capacity >= 12 && plan.page_len > 1 {
        control_sparse(plan, work, hero, pins);
    } else {
        add_pane_raw(plan, hero, clip(work, body), true);
    }
}

fn control_sparse(plan: &mut LayoutPlan, work: Rect, hero: usize, pins: [Option<usize>; 5]) {
    let count = pins.iter().flatten().count() as u32;
    if count == 0 {
        add_pane_raw(plan, hero, work, true);
        return;
    }
    let gap = u16::from(work.width >= 8);
    let main_width = work
        .width
        .saturating_sub(control_side_width(work.width))
        .saturating_sub(gap);
    add_pane_raw(
        plan,
        hero,
        Rect {
            width: main_width,
            ..work
        },
        true,
    );
    let side_x = work.x.saturating_add(main_width).saturating_add(gap);
    let side_width = work.right().saturating_sub(side_x);
    let row_gap = u16::from(u32::from(work.height) >= count * 4);
    for (row, item) in pins.into_iter().flatten().enumerate() {
        let (y, height) = axis_slice(work.y, work.height, row as u32, count, row_gap);
        add_pane_raw(plan, item, Rect::new(side_x, y, side_width, height), false);
    }
}

fn control_rail_width(width: u16) -> u16 {
    let desired = (width / 4 + 5).clamp(22, 27);
    desired.min(width.saturating_sub(1))
}

fn control_twelve(plan: &mut LayoutPlan, work: Rect, hero: usize, pins: [Option<usize>; 5]) {
    let lower = (work.height / 3)
        .clamp(9, 15)
        .min(work.height.saturating_sub(1));
    let top_h = work.height.saturating_sub(lower).saturating_sub(1);
    let side_w = control_side_width(work.width);
    let main_w = work.width.saturating_sub(side_w).saturating_sub(1);
    let main = Rect::new(work.x, work.y, main_w, top_h);
    add_pane_raw(plan, hero, clip(main, work), true);
    let side_x = work.x.saturating_add(main_w).saturating_add(1);
    let split = top_h.div_ceil(2);
    let upper = Rect::new(side_x, work.y, side_w, split);
    let lower_side = Rect::new(
        side_x,
        work.y.saturating_add(split).saturating_add(1),
        side_w,
        top_h.saturating_sub(split).saturating_sub(1),
    );
    let bottom_y = work.y.saturating_add(top_h).saturating_add(1);
    let slots = [
        upper,
        lower_side,
        bottom_cell(work, bottom_y, lower, 0),
        bottom_cell(work, bottom_y, lower, 1),
        bottom_cell(work, bottom_y, lower, 2),
    ];
    for (pin, rect) in pins.into_iter().zip(slots) {
        if let Some(index) = pin {
            add_pane_raw(plan, index, clip(rect, work), false);
        }
    }
}

fn control_side_width(width: u16) -> u16 {
    let desired = ((u32::from(width) * 3 / 10) as u16).clamp(26, 46);
    desired.min(width.saturating_sub(1))
}

fn bottom_cell(work: Rect, y: u16, height: u16, col: u16) -> Rect {
    let width = u32::from(work.width.saturating_sub(2));
    let start = width * u32::from(col) / 3;
    let end = width * u32::from(col + 1) / 3;
    Rect::new(
        work.x.saturating_add(start as u16).saturating_add(col),
        y,
        end.saturating_sub(start) as u16,
        height,
    )
}

fn command_grid_anchored(plan: &mut LayoutPlan, body: Rect, page: &[usize], selected: usize) {
    let (max_cols, max_rows) = grid_shape(body);
    let rows = (page.len() as u32).div_ceil(max_cols).clamp(1, max_rows);
    for (r, row) in page
        .chunks(max_cols as usize)
        .take(rows as usize)
        .enumerate()
    {
        let cols = row.len() as u32;
        for (c, &index) in row.iter().enumerate() {
            let rect = grid_cell(body, c as u32, r as u32, cols, rows);
            add_pane_raw(plan, index, rect, index == selected);
        }
    }
}

fn grid_shape(body: Rect) -> (u32, u32) {
    if body.width >= 100 && body.height >= 22 {
        (3, 2)
    } else if body.width >= 60 && body.height >= 16 {
        (2, 2)
    } else {
        (1, 1)
    }
}

fn grid_cell(body: Rect, col: u32, row: u32, cols: u32, rows: u32) -> Rect {
    let col_gap = u16::from(body.width as u32 >= cols * 4);
    let row_gap = u16::from(body.height as u32 >= rows * 4);
    let (x, width) = axis_slice(body.x, body.width, col, cols, col_gap);
    let (y, height) = axis_slice(body.y, body.height, row, rows, row_gap);
    Rect::new(x, y, width, height)
}

fn axis_slice(origin: u16, size: u16, index: u32, count: u32, gap: u16) -> (u16, u16) {
    let usable = u32::from(size.saturating_sub(gap.saturating_mul((count - 1) as u16)));
    let start_units = usable * index / count;
    let end_units = usable * (index + 1) / count;
    let shift = u32::from(gap) * index;
    let start = u32::from(origin) + start_units + shift;
    let end = u32::from(origin) + end_units + shift;
    (start as u16, end.saturating_sub(start) as u16)
}

fn dual_scope_anchored(plan: &mut LayoutPlan, body: Rect, page: &[usize], selected: usize) {
    if page.len() == 1 {
        add_pane_raw(plan, page[0], body, true);
        return;
    }
    let gap = u16::from(body.width >= 8);
    let usable = body.width.saturating_sub(gap);
    let left_w = usable / 2;
    let right_w = usable - left_w;
    add_pane_raw(
        plan,
        page[0],
        Rect::new(body.x, body.y, left_w, body.height),
        page[0] == selected,
    );
    add_pane_raw(
        plan,
        page[1],
        Rect::new(
            body.x.saturating_add(left_w).saturating_add(gap),
            body.y,
            right_w,
            body.height,
        ),
        page[1] == selected,
    );
}

fn add_pane_raw(plan: &mut LayoutPlan, index: usize, rect: Rect, primary: bool) {
    if plan.pane_count >= plan.panes.len() {
        return;
    }
    if plan
        .panes_slice()
        .iter()
        .flatten()
        .any(|pane| pane.index == index)
    {
        return;
    }
    plan.panes[plan.pane_count] = Some(PaneSlot {
        index,
        rect,
        primary,
    });
    plan.pane_count += 1;
}

type NeighborCandidate = ((u8, u32, u32, usize), DeskZone);

/// Finds the spatial neighbor of `from` in direction `dir`, honoring opposite-move memory.
pub fn neighbor(
    plan: &LayoutPlan,
    from: DeskZone,
    dir: Dir,
    last_move: Option<(Dir, DeskZone)>,
) -> Option<DeskZone> {
    let origin = zone_rect(plan, from)?;
    if let Some(back) = remembered_opposite(plan, origin, dir, last_move) {
        return Some(back);
    }
    let mut best: Option<NeighborCandidate> = None;
    if let Some(rail) = plan.rail {
        consider_neighbor(&mut best, from, origin, dir, DeskZone::Rail, rail, 0);
    }
    for (slot, pane) in plan.panes_slice().iter().enumerate() {
        if let Some(p) = pane {
            consider_neighbor(
                &mut best,
                from,
                origin,
                dir,
                DeskZone::Pane(slot),
                p.rect,
                slot + 1,
            );
        }
    }
    best.map(|(_, zone)| zone)
}

fn remembered_opposite(
    plan: &LayoutPlan,
    origin: Rect,
    dir: Dir,
    last_move: Option<(Dir, DeskZone)>,
) -> Option<DeskZone> {
    let (prev_dir, prev_zone) = last_move?;
    if prev_dir != dir.opposite() {
        return None;
    }
    let cand = zone_rect(plan, prev_zone)?;
    beyond(origin, cand, dir).map(|_| prev_zone)
}

fn consider_neighbor(
    best: &mut Option<NeighborCandidate>,
    from: DeskZone,
    origin: Rect,
    dir: Dir,
    zone: DeskZone,
    rect: Rect,
    order: usize,
) {
    if zone == from {
        return;
    }
    if let Some(key) = score_candidate(origin, rect, dir, order)
        && best.is_none_or(|(best_key, _)| key < best_key)
    {
        *best = Some((key, zone));
    }
}

fn zone_rect(plan: &LayoutPlan, zone: DeskZone) -> Option<Rect> {
    match zone {
        DeskZone::Rail => plan.rail,
        DeskZone::Pane(slot) => plan.panes_slice().get(slot).and_then(|p| p.map(|s| s.rect)),
    }
}

fn beyond(from: Rect, cand: Rect, dir: Dir) -> Option<u32> {
    match dir {
        Dir::Right if u32::from(cand.x) >= rect_end(from) => {
            Some(u32::from(cand.x) - rect_end(from))
        }
        Dir::Left if rect_end(cand) <= u32::from(from.x) => {
            Some(u32::from(from.x) - rect_end(cand))
        }
        Dir::Down if u32::from(cand.y) >= rect_bottom(from) => {
            Some(u32::from(cand.y) - rect_bottom(from))
        }
        Dir::Up if rect_bottom(cand) <= u32::from(from.y) => {
            Some(u32::from(from.y) - rect_bottom(cand))
        }
        _ => None,
    }
}

fn sideways_overlap(from: Rect, cand: Rect, dir: Dir) -> bool {
    match dir {
        Dir::Left | Dir::Right => {
            u32::from(from.y) < rect_bottom(cand) && u32::from(cand.y) < rect_bottom(from)
        }
        Dir::Up | Dir::Down => {
            u32::from(from.x) < rect_end(cand) && u32::from(cand.x) < rect_end(from)
        }
    }
}

fn score_candidate(
    from: Rect,
    cand: Rect,
    dir: Dir,
    order: usize,
) -> Option<(u8, u32, u32, usize)> {
    let gap = beyond(from, cand, dir)?;
    let overlap_rank = u8::from(!sideways_overlap(from, cand, dir));
    let side_dist = match dir {
        Dir::Left | Dir::Right => {
            center2(from.y, from.height).abs_diff(center2(cand.y, cand.height))
        }
        Dir::Up | Dir::Down => center2(from.x, from.width).abs_diff(center2(cand.x, cand.width)),
    };
    Some((overlap_rank, gap, side_dist, order))
}

fn center2(start: u16, len: u16) -> u32 {
    u32::from(start) * 2 + u32::from(len)
}

fn contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && row >= rect.y
        && u32::from(col) < u32::from(rect.x) + u32::from(rect.width)
        && u32::from(row) < u32::from(rect.y) + u32::from(rect.height)
}

fn clip(rect: Rect, bounds: Rect) -> Rect {
    let x = rect.x.max(bounds.x);
    let y = rect.y.max(bounds.y);
    let right = rect_end(rect).min(rect_end(bounds));
    let bottom = rect_bottom(rect).min(rect_bottom(bounds));
    if right <= u32::from(x) || bottom <= u32::from(y) {
        return Rect::new(bounds.x, bounds.y, 0, 0);
    }
    Rect::new(
        x,
        y,
        (right - u32::from(x)) as u16,
        (bottom - u32::from(y)) as u16,
    )
}

fn rect_end(rect: Rect) -> u32 {
    u32::from(rect.x) + u32::from(rect.width)
}

fn rect_bottom(rect: Rect) -> u32 {
    u32::from(rect.y) + u32::from(rect.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(width: u16, height: u16) -> Rect {
        Rect::new(2, 3, width, height)
    }

    fn assert_inside(outer: Rect, inner: Rect) {
        assert!(inner.x >= outer.x && inner.y >= outer.y);
        assert!(rect_end(inner) <= rect_end(outer));
        assert!(rect_bottom(inner) <= rect_bottom(outer));
    }

    #[test]
    fn layout_names_and_cycle_are_stable() {
        let mut layout = DeskLayout::ControlDesk;
        let mut names = Vec::new();
        for _ in 0..4 {
            names.push((layout.name(), layout.short()));
            layout = layout.next();
        }
        assert_eq!(layout, DeskLayout::ControlDesk);
        assert_eq!(names[0], ("Control Desk", "DESK"));
        assert_eq!(names[3], ("Cinema", "CINE"));
    }

    #[test]
    fn all_layouts_stay_inside_body_across_terminal_sizes() {
        let layouts = [
            DeskLayout::ControlDesk,
            DeskLayout::CommandGrid,
            DeskLayout::DualScope,
            DeskLayout::Cinema,
        ];
        let sizes = [(160, 50), (80, 24), (40, 12), (1, 1), (0, 0)];
        for layout in layouts {
            for (width, height) in sizes {
                let outer = body(width, height);
                let plan = solve(layout, outer, 2, 3, 12, 12);
                for pane in plan.panes_slice().iter().flatten() {
                    assert_inside(outer, pane.rect);
                }
                if let Some(rail) = plan.rail {
                    assert_inside(outer, rail);
                }
            }
        }
    }

    #[test]
    fn control_desk_matches_desk_geometry_for_twelve_slots() {
        let outer = Rect::new(0, 0, 160, 50);
        let plan = solve(DeskLayout::ControlDesk, outer, 4, 5, 12, 12);
        let rail = plan.rail.unwrap();
        assert_eq!(rail.width, 27);
        assert_eq!(plan.pane_count, 6);
        let panes: Vec<_> = plan.panes_slice().iter().flatten().collect();
        assert_eq!(panes[0].index, 4);
        assert!(panes[0].primary);
        assert_eq!(
            panes
                .iter()
                .skip(1)
                .map(|pane| pane.index)
                .collect::<Vec<_>>(),
            vec![8, 9, 0, 5, 3]
        );
        assert_eq!(panes[0].rect, Rect::new(28, 0, 92, 34));
        assert_eq!(panes[1].rect, Rect::new(121, 0, 39, 17));
    }

    #[test]
    fn control_desk_neighbor_navigation_and_opposite_memory() {
        let outer = Rect::new(0, 0, 160, 50);
        let plan = solve(DeskLayout::ControlDesk, outer, 5, 6, 16, 16);
        assert_eq!(
            neighbor(&plan, DeskZone::Rail, Dir::Right, None),
            Some(DeskZone::Pane(0))
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(0), Dir::Left, None),
            Some(DeskZone::Rail)
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(0), Dir::Right, None),
            Some(DeskZone::Pane(1))
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(1), Dir::Down, None),
            Some(DeskZone::Pane(2))
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(2), Dir::Down, None),
            Some(DeskZone::Pane(5))
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(3), Dir::Left, None),
            Some(DeskZone::Rail)
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(3), Dir::Right, None),
            Some(DeskZone::Pane(4))
        );
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(4), Dir::Right, None),
            Some(DeskZone::Pane(5))
        );
        // Opposite-move memory returns Hero -> B1 when arriving from B1 -> Up -> Hero.
        assert_eq!(
            neighbor(
                &plan,
                DeskZone::Pane(0),
                Dir::Down,
                Some((Dir::Up, DeskZone::Pane(3)))
            ),
            Some(DeskZone::Pane(3))
        );
    }

    #[test]
    fn command_grid_anchors_pages_and_traverses_2d_neighbors() {
        let outer = body(160, 50);
        let enabled: Vec<usize> = (0..10).collect();
        let p0 = solve_anchored(
            DeskLayout::CommandGrid,
            outer,
            &enabled,
            0,
            0,
            [None; 5],
            16,
        );
        let p4 = solve_anchored(
            DeskLayout::CommandGrid,
            outer,
            &enabled,
            4,
            4,
            [None; 5],
            16,
        );
        assert_eq!(p0.pane_count, 6);
        assert_eq!(p4.pane_count, 6);
        let ids0: Vec<_> = p0.panes_slice().iter().flatten().map(|s| s.index).collect();
        let ids4: Vec<_> = p4.panes_slice().iter().flatten().map(|s| s.index).collect();
        assert_eq!(ids0, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(
            ids4, ids0,
            "highlighting within a page must not shift panes"
        );
        assert_eq!(
            neighbor(&p0, DeskZone::Pane(0), Dir::Right, None),
            Some(DeskZone::Pane(1))
        );
        assert_eq!(
            neighbor(&p0, DeskZone::Pane(0), Dir::Down, None),
            Some(DeskZone::Pane(3))
        );
        assert_eq!(neighbor(&p0, DeskZone::Pane(0), Dir::Left, None), None);
        // Second page has only 4 panes (no wrapping duplicates).
        let page2 = solve_anchored(
            DeskLayout::CommandGrid,
            outer,
            &enabled,
            7,
            7,
            [None; 5],
            16,
        );
        let ids2: Vec<_> = page2
            .panes_slice()
            .iter()
            .flatten()
            .map(|s| s.index)
            .collect();
        assert_eq!(ids2, vec![6, 7, 8, 9]);
    }

    #[test]
    fn one_widget_uses_the_whole_body_and_no_redundant_rail() {
        let area = Rect::new(2, 3, 120, 35);
        for mode in [
            DeskLayout::ControlDesk,
            DeskLayout::CommandGrid,
            DeskLayout::DualScope,
            DeskLayout::Cinema,
        ] {
            let plan = solve_anchored(mode, area, &[7], 7, 7, [None; 5], 16);
            assert!(plan.rail.is_none());
            assert_eq!(plan.page_len, 1);
            assert_eq!(plan.pane_count, 1);
            let pane = plan.panes_slice()[0].unwrap();
            assert_eq!(pane.index, 7);
            assert_eq!(pane.rect, area);
        }
    }

    #[test]
    fn grid_stretches_the_last_partial_row() {
        let area = body(160, 50);
        let plan = solve_anchored(
            DeskLayout::CommandGrid,
            area,
            &[0, 1, 2, 3],
            0,
            0,
            [None; 5],
            16,
        );
        let fourth = plan.panes_slice()[3].unwrap().rect;
        assert_eq!(fourth.width, area.width);
        assert_eq!(fourth.x, area.x);
        assert_eq!(fourth.bottom(), area.bottom());
        assert_eq!(
            neighbor(&plan, DeskZone::Pane(1), Dir::Down, None),
            Some(DeskZone::Pane(3))
        );
    }

    #[test]
    fn control_desk_uses_rail_for_six_and_focus_for_one() {
        let outer = Rect::new(0, 0, 100, 30);
        let six = solve(DeskLayout::ControlDesk, outer, 2, 3, 12, 6);
        assert_eq!(six.rail.unwrap().width, 27);
        assert_eq!(six.pane_count, 1);
        let one = solve(DeskLayout::ControlDesk, outer, 2, 3, 12, 1);
        assert!(one.rail.is_none());
        assert_eq!(one.panes_slice()[0].unwrap().rect, outer);
    }

    #[test]
    fn command_grid_shape_tracks_width_and_height() {
        let wide = solve(DeskLayout::CommandGrid, body(160, 50), 2, 3, 12, 12);
        let medium = solve(DeskLayout::CommandGrid, body(80, 24), 2, 3, 12, 12);
        let small = solve(DeskLayout::CommandGrid, body(40, 12), 2, 3, 12, 12);
        assert_eq!(wide.pane_count, 6);
        assert_eq!(medium.pane_count, 4);
        assert_eq!(small.pane_count, 1);
        assert!(
            wide.panes_slice()
                .iter()
                .flatten()
                .all(|pane| pane.rect.width > 0)
        );
    }

    #[test]
    fn dual_scope_anchors_pairs_and_moves_left_right() {
        let outer = body(101, 20);
        let enabled: Vec<usize> = (0..12).collect();
        let left = solve_anchored(DeskLayout::DualScope, outer, &enabled, 4, 4, [None; 5], 12);
        let right = solve_anchored(DeskLayout::DualScope, outer, &enabled, 5, 5, [None; 5], 12);
        let lp: Vec<_> = left.panes_slice().iter().flatten().collect();
        let rp: Vec<_> = right.panes_slice().iter().flatten().collect();
        assert_eq!((lp[0].index, lp[1].index), (4, 5));
        assert_eq!((rp[0].index, rp[1].index), (4, 5));
        assert_eq!(lp[0].rect.width + lp[1].rect.width, 100);
        assert_eq!(
            neighbor(&left, DeskZone::Pane(0), Dir::Right, None),
            Some(DeskZone::Pane(1))
        );
        assert_eq!(
            neighbor(&right, DeskZone::Pane(1), Dir::Left, None),
            Some(DeskZone::Pane(0))
        );
        assert_eq!(neighbor(&left, DeskZone::Pane(0), Dir::Down, None), None);
    }

    #[test]
    fn cinema_gives_selected_the_full_body() {
        let outer = body(80, 24);
        let plan = solve(DeskLayout::Cinema, outer, 7, 2, 12, 12);
        let pane = plan.panes_slice()[0].unwrap();
        assert_eq!(pane.index, 7);
        assert_eq!(pane.rect, outer);
        assert!(pane.primary);
    }

    #[test]
    fn hit_map_reports_reverse_z_order_and_clears() {
        let mut hits = HitMap::default();
        let rect = Rect::new(1, 1, 10, 4);
        assert!(hits.push(rect, HitTarget::Pane(1)));
        assert!(hits.push(Rect::new(2, 2, 3, 2), HitTarget::LayoutPill));
        assert_eq!(hits.hit_test(3, 3), Some(HitTarget::LayoutPill));
        assert_eq!(hits.hit_test(8, 3), Some(HitTarget::Pane(1)));
        assert_eq!(hits.hit_test(30, 3), None);
        hits.clear();
        assert!(hits.is_empty());
        assert_eq!(hits.hit_test(3, 3), None);
    }

    #[test]
    fn hit_map_capacity_is_fixed_at_128() {
        let mut hits = HitMap::default();
        for index in 0..128 {
            assert!(hits.push(Rect::new(0, 0, 1, 1), HitTarget::Pane(index)));
        }
        assert!(!hits.push(Rect::new(0, 0, 1, 1), HitTarget::ThemePill));
        assert_eq!(hits.len(), 128);
    }
}
