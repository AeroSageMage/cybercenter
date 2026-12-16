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
}

impl LayoutPlan {
    pub fn panes_slice(&self) -> &[Option<PaneSlot>] {
        let end = self.pane_count.min(self.panes.len());
        &self.panes[..end]
    }
}

pub fn solve(
    mode: DeskLayout,
    body: Rect,
    selected: usize,
    secondary: usize,
    widget_count: usize,
    capacity: usize,
) -> LayoutPlan {
    let mut plan = LayoutPlan {
        mode,
        ..LayoutPlan::default()
    };
    if widget_count == 0 {
        return plan;
    }
    let selected = selected % widget_count;
    match mode {
        DeskLayout::ControlDesk => control_desk(&mut plan, body, selected, widget_count, capacity),
        DeskLayout::CommandGrid => command_grid(&mut plan, body, selected, widget_count),
        DeskLayout::DualScope => dual_scope(&mut plan, body, selected, secondary, widget_count),
        DeskLayout::Cinema => add_pane(&mut plan, selected, body, true, widget_count),
    }
    plan
}

fn control_desk(
    plan: &mut LayoutPlan,
    body: Rect,
    selected: usize,
    widget_count: usize,
    capacity: usize,
) {
    if capacity < 6 {
        add_pane(plan, selected, body, true, widget_count);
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
    if capacity >= 12 {
        control_twelve(plan, work, selected, widget_count);
    } else {
        add_pane(plan, selected, clip(work, body), true, widget_count);
    }
}

fn control_rail_width(width: u16) -> u16 {
    let desired = (width / 4 + 5).clamp(22, 27);
    desired.min(width.saturating_sub(1))
}

fn control_twelve(plan: &mut LayoutPlan, work: Rect, selected: usize, widget_count: usize) {
    let lower = (work.height / 3)
        .clamp(9, 15)
        .min(work.height.saturating_sub(1));
    let top_h = work.height.saturating_sub(lower).saturating_sub(1);
    let side_w = control_side_width(work.width);
    let main_w = work.width.saturating_sub(side_w).saturating_sub(1);
    let main = Rect::new(work.x, work.y, main_w, top_h);
    add_pane(plan, selected, clip(main, work), true, widget_count);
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
    supporting(selected, widget_count)
        .zip(slots)
        .for_each(|(index, rect)| add_pane(plan, index, clip(rect, work), false, widget_count));
}

fn control_side_width(width: u16) -> u16 {
    let desired = ((u32::from(width) * 3 / 10) as u16).clamp(26, 46);
    desired.min(width.saturating_sub(1))
}

fn supporting(selected: usize, widget_count: usize) -> impl Iterator<Item = usize> {
    let order = if widget_count == 16 {
        [11, 15, 0, 6, 4, 9]
    } else if widget_count >= 14 {
        [9, 13, 0, 5, 3, 8]
    } else if widget_count >= 13 {
        [8, 12, 0, 5, 3, 9]
    } else {
        [8, 9, 0, 5, 3, 7]
    };
    order
        .into_iter()
        .chain((0..widget_count).filter(move |index| !order.contains(index)))
        .filter(move |&index| index != selected && index < widget_count)
        .take(5)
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

fn command_grid(plan: &mut LayoutPlan, body: Rect, selected: usize, widget_count: usize) {
    let (cols, rows) = grid_shape(body);
    let cells = (cols * rows) as usize;
    for cell in 0..cells {
        let rect = grid_cell(body, cell as u32 % cols, cell as u32 / cols, cols, rows);
        add_pane(plan, selected + cell, rect, cell == 0, widget_count);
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

fn dual_scope(
    plan: &mut LayoutPlan,
    body: Rect,
    selected: usize,
    secondary: usize,
    widget_count: usize,
) {
    if widget_count == 1 {
        add_pane(plan, selected, body, true, widget_count);
        return;
    }
    let mut other = secondary % widget_count;
    if other == selected {
        other = (selected + 1) % widget_count;
    }
    let gap = u16::from(body.width >= 8);
    let usable = body.width.saturating_sub(gap);
    let left_w = usable / 2;
    let right_w = usable - left_w;
    add_pane(
        plan,
        selected,
        Rect::new(body.x, body.y, left_w, body.height),
        true,
        widget_count,
    );
    add_pane(
        plan,
        other,
        Rect::new(
            body.x.saturating_add(left_w).saturating_add(gap),
            body.y,
            right_w,
            body.height,
        ),
        false,
        widget_count,
    );
}

fn add_pane(plan: &mut LayoutPlan, index: usize, rect: Rect, primary: bool, widget_count: usize) {
    if widget_count == 0 || plan.pane_count >= plan.panes.len() {
        return;
    }
    let index = index % widget_count;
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
    fn dual_scope_splits_and_autopicks_distinct_secondary() {
        let outer = body(101, 20);
        let plan = solve(DeskLayout::DualScope, outer, 4, 4, 12, 12);
        let panes: Vec<_> = plan.panes_slice().iter().flatten().collect();
        assert_eq!(panes.len(), 2);
        assert_eq!(panes[0].index, 4);
        assert_eq!(panes[1].index, 5);
        assert_eq!(panes[0].rect.width + panes[1].rect.width, 100);
        assert!(panes[0].primary && !panes[1].primary);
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
