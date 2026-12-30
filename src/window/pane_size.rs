//! Geometry for panes that aren't drawn: programs starting, and tabs that are hidden.
//! Layout metrics are shared with the renderer; normal resize still handles pixel rounding.

use super::*;
use crate::layout::Header;

pub(super) fn node_border(n: &Node, focused: bool) -> Option<&Line> {
    n.focus.as_ref().filter(|_| focused).and_then(|f| f.border.as_ref()).or(n.border.as_ref())
}

pub(super) fn padding(n: &Node) -> (f32, f32) {
    n.padding.map_or((0.0, 0.0), |p| p.axes())
}

#[derive(Clone, Copy)]
pub(super) struct TabFrame<'a> {
    pub(super) style: &'a PaneFrame,
    show_focus: bool,
}

impl<'a> TabFrame<'a> {
    pub(super) fn for_tab(style: &'a PaneFrame, tab: &Tab) -> Option<Self> {
        Self::new(style, tab.root.panes().len(), tab.shown())
    }

    pub(super) fn new(style: &'a PaneFrame, panes: usize, shown: &Node) -> Option<Self> {
        let split = panes > 1;
        (style.lone || split).then_some(Self {
            style,
            show_focus: style.focus_lone.unwrap_or(true) || (split && !shown.is_pane()),
        })
    }

    pub(super) fn border(self, focused: bool) -> Option<&'a Line> {
        if focused && self.show_focus {
            self.style.focus.as_ref().or(self.style.border.as_ref())
        } else {
            self.style.border.as_ref()
        }
    }
}

pub(super) fn header_height(header: &Header) -> f32 {
    header.height.unwrap_or(HEADER_HEIGHT)
}

pub(super) fn gap(n: &Node, frame: Option<&PaneFrame>) -> f32 {
    n.gap.or(frame.and_then(|f| f.gap)).unwrap_or(0.0)
}

pub(super) fn separator_width(n: &Node, gap: f32) -> f32 {
    gap + n.divider.as_ref().map_or(0.0, |line| line.width)
}

pub(super) fn weight(n: &Node) -> f32 {
    match n.size {
        Some(Span::Px { .. }) => 0.0,
        Some(Span::Weight { weight }) => weight,
        None => 1.0,
    }
}

/// The nearest split along an axis around a pane: what shows there, and which of it holds the pane.
fn split_of<'a>(root: &'a Node, pane: &str, axis: Axis) -> Option<(Vec<&'a Node>, usize)> {
    let path = root.path_to(pane)?;
    path.windows(2).rev().find_map(|step| {
        let node = root.find(&step[0]).filter(|n| n.axis() == Some(axis))?;
        let shown: Vec<_> = node.children().iter().filter(|n| !n.hidden).collect();
        let at = shown.iter().position(|n| n.id == step[1])?;
        (shown.len() > 1).then_some((shown, at))
    })
}

/// None where a side has a size in pixels.
fn share(children: &[&Node], at: usize) -> Option<f32> {
    let all: f32 = children.iter().map(|n| weight(n)).sum();
    (!children.iter().any(|n| matches!(n.size, Some(Span::Px { .. }))) && all > 0.0).then(|| weight(children[at]) / all)
}

fn inset(size: Size<Pixels>, x: f32, y: f32) -> Size<Pixels> {
    gpui::size((size.width - px(x)).max(px(0.0)), (size.height - px(y)).max(px(0.0)))
}

fn content_size(n: &Node, size: Size<Pixels>, focused: bool, zoom: f32) -> Size<Pixels> {
    let border = node_border(n, focused).map_or(0.0, |line| line.width);
    let (y, x) = padding(n);
    inset(size, 2.0 * (x + border) * zoom, 2.0 * (y + border) * zoom)
}

/// Flex shares after fixed siblings, gaps and min/max constraints.
fn shares(children: &[&Node], available: f32, zoom: f32) -> Vec<f32> {
    let mut sizes = vec![0.0; children.len()];
    let mut pending = Vec::new();
    let mut left = available;
    for (i, n) in children.iter().enumerate() {
        match n.size {
            Some(Span::Px { px }) => {
                sizes[i] = (px * zoom).max(n.min.unwrap_or(0.0) * zoom).min(n.max.unwrap_or(f32::INFINITY) * zoom);
                left -= sizes[i];
            }
            _ => pending.push(i),
        }
    }
    let total_weight = pending.iter().map(|&i| weight(children[i])).sum::<f32>().max(f32::EPSILON);
    let initial_free = left.max(0.0);
    while !pending.is_empty() {
        let total = pending.iter().map(|&i| weight(children[i])).sum::<f32>().max(f32::EPSILON);
        // Grow factors stay normalized to the original siblings after an item freezes.
        let free = left.max(0.0).min(initial_free * (total / total_weight));
        let mut violations = Vec::new();
        for &i in &pending {
            let n = children[i];
            let share = free * weight(n) / total;
            sizes[i] = share.min(n.max.unwrap_or(f32::INFINITY) * zoom).max(n.min.unwrap_or(0.0) * zoom);
            violations.push((i, sizes[i] - share));
        }
        let total_violation = violations.iter().map(|(_, violation)| violation).sum::<f32>();
        if total_violation == 0.0 { break; }
        for (i, violation) in violations {
            if (total_violation > 0.0 && violation <= 0.0) || (total_violation < 0.0 && violation >= 0.0) { continue; }
            left -= sizes[i];
            pending.retain(|&j| j != i);
        }
    }
    sizes
}

fn block_bounds(n: &Node, bounds: Bounds<Pixels>, target: &str, frame: Option<&PaneFrame>, focused: &HashSet<String>, zoom: f32) -> Option<Bounds<Pixels>> {
    if n.hidden { return None; }
    let border = node_border(n, focused.contains(&n.id)).map_or(0.0, |line| line.width) * zoom;
    let mut origin = bounds.origin + point(px(border), px(border));
    let size = inset(bounds.size, 2.0 * border, 2.0 * border);
    if n.content().is_some() {
        return (n.id == target).then_some(Bounds::new(origin, size));
    }
    let (y, x) = padding(n);
    origin += point(px(x * zoom), px(y * zoom));
    let size = content_size(n, bounds.size, focused.contains(&n.id), zoom);
    match &n.kind {
        Kind::Row { children } | Kind::Column { children } => {
            let row = n.axis() == Some(Axis::Row);
            let children: Vec<_> = children.iter().filter(|n| !n.hidden).collect();
            let separator = separator_width(n, gap(n, frame)) * zoom;
            let available = f32::from(if row { size.width } else { size.height }) - separator * children.len().saturating_sub(1) as f32;
            for (child, span) in children.iter().zip(shares(&children, available, zoom)) {
                let size = if row { gpui::size(px(span), size.height) } else { gpui::size(size.width, px(span)) };
                if let Some(bounds) = block_bounds(child, Bounds::new(origin, size), target, frame, focused, zoom) { return Some(bounds); }
                if row { origin.x += px(span + separator); } else { origin.y += px(span + separator); }
            }
            None
        }
        Kind::Stack { header, .. } => {
            let height = header.as_ref().map_or(0.0, header_height) * zoom;
            if header.as_ref().is_some_and(|h| !h.bottom()) { origin.y += px(height); }
            block_bounds(n.active_child()?, Bounds::new(origin, inset(size, 0.0, height)), target, frame, focused, zoom)
        }
        _ => None,
    }
}

fn pane_size(n: &Node, size: Size<Pixels>, target: &str, frame: Option<TabFrame<'_>>, focused: &HashSet<String>, zoom: f32) -> Option<Size<Pixels>> {
    let bounds = block_bounds(n, Bounds::new(Point::default(), size), target, frame.map(|f| f.style), focused, zoom)?;
    let n = n.find(target)?;
    let (y, x) = padding(n);
    let mut size = inset(bounds.size, 2.0 * x * zoom, 2.0 * y * zoom);
    if let Some(frame) = frame.filter(|_| n.is_pane()) {
        let border = frame.border(focused.contains(&n.id)).map_or(0.0, |line| line.width) * zoom;
        let header = frame.style.header.as_ref().filter(|h| !h.hover()).map_or(0.0, header_height) * zoom;
        size = inset(size, 2.0 * border, 2.0 * border + header);
    }
    Some(size)
}

#[cfg(test)]
mod tests {
    use super::{TabFrame, pane_size};
    use crate::layout::{Axis, Content, Line, Node, PaneFrame};
    use crate::model::Tab;
    use gpui::px;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn a_single_pane_uses_the_resting_border_and_keeps_its_header() {
        let mut style: PaneFrame = serde_json::from_value(json!({
            "lone": true,
            "focus_lone": false,
            "focus": { "width": 3, "color": "accent" },
            "header": { "height": 10, "content": { "mod": "pane" } }
        })).unwrap();
        let tab = Tab::new("tab", "", "a", "t1");
        let size = gpui::size(px(100.), px(80.));
        let focused = HashSet::from(["a".into()]);
        let inner = |frame: TabFrame<'_>| pane_size(&tab.root, size, "a", Some(frame), &focused, 1.).unwrap();

        let frame = TabFrame::new(&style, 1, tab.shown()).unwrap();
        assert!(frame.border(true).is_none());
        assert_eq!(inner(frame), gpui::size(px(100.), px(70.)));

        style.border = Some(Line { width: 3., color: "border".into() });
        let frame = TabFrame::new(&style, 1, tab.shown()).unwrap();
        assert_eq!(frame.border(true).unwrap().color, "border");
        assert_eq!(inner(frame), gpui::size(px(94.), px(64.)));

        style.focus_lone = None;
        let frame = TabFrame::new(&style, 1, tab.shown()).unwrap();
        assert_eq!(frame.border(true).unwrap().color, "accent");
        assert_eq!(inner(frame), gpui::size(px(94.), px(64.)));
    }

    #[test]
    fn the_focus_line_can_show_only_in_an_unzoomed_split() {
        let mut style: PaneFrame = serde_json::from_value(json!({
            "focus_lone": false,
            "focus": { "width": 3, "color": "accent" }
        })).unwrap();
        let mut tab = Tab::new("tab", "", "a", "t1");
        let other = Node::block("b", Content::Terminal { terminal: "t2".into() });
        assert!(tab.root.split("a", Axis::Row, other, "row".into()));
        let size = gpui::size(px(100.), px(80.));
        let focused = HashSet::from(["a".into()]);
        let inner = |shown: &Node, frame: TabFrame<'_>| pane_size(shown, size, "a", Some(frame), &focused, 1.).unwrap();

        let frame = TabFrame::new(&style, 2, tab.shown()).unwrap();
        assert_eq!(frame.border(true).unwrap().color, "accent");
        assert!(frame.border(false).is_none());
        assert_eq!(inner(tab.shown(), frame), gpui::size(px(44.), px(74.)));

        tab.zoomed = Some("a".into());
        let frame = TabFrame::new(&style, 2, tab.shown()).unwrap();
        assert!(frame.border(true).is_none());
        assert_eq!(inner(tab.shown(), frame), size);

        style.focus_lone = None;
        let frame = TabFrame::new(&style, 2, tab.shown()).unwrap();
        assert_eq!(frame.border(true).unwrap().color, "accent");
        assert_eq!(inner(tab.shown(), frame), gpui::size(px(94.), px(74.)));
    }
}

/// The tab area and the cell size.
type Geometry = (Size<Pixels>, Size<Pixels>);

/// Whether hidden tabs fit the window: the geometry seen at the last tick, and
/// whether they were sized for it.
#[derive(Default)]
pub(super) enum HiddenFit {
    #[default]
    Unknown,
    Seen(Geometry),
    Done(Geometry),
}

impl AppWindow {
    pub(super) fn initial_size(&self, root: &Node, pane: &str, window: &Window) -> Option<(u16, u16)> {
        let focused = root.path_to(pane)?.into_iter().collect();
        self.displayed_size(root, root.panes().len(), pane, &focused, window)
    }

    /// The grid `pane` gets when `tab` is the one shown.
    pub(super) fn shown_size(&self, tab: &Tab, pane: &str, window: &Window) -> Option<(u16, u16)> {
        let focused = tab.focused_pane().and_then(|f| tab.root.path_to(&f)).unwrap_or_default().into_iter().collect();
        self.displayed_size(tab.shown(), tab.root.panes().len(), pane, &focused, window)
    }

    /// `shown`: the tree on screen; `panes`: how many the tab has (its frame needs more than one, or `lone`).
    fn displayed_size(&self, shown: &Node, panes: usize, pane: &str, focused: &HashSet<String>, window: &Window) -> Option<(u16, u16)> {
        let (context, area) = self.context_area()?;
        let frame = match context.content() {
            Some(Content::Context { pane: Some(frame), .. }) => TabFrame::new(frame, panes, shown),
            _ => None,
        };
        let zoom = settings::zoom();
        // The absolute bounds canvas already excludes the context border (padding box).
        let (y, x) = padding(context);
        let size = inset(area, 2.0 * x * zoom, 2.0 * y * zoom);
        let size = pane_size(shown, size, pane, frame, focused, zoom)?;
        Some(crate::terminal::grid_size(size, crate::terminal::cell_size(window)))
    }

    /// Use the full split layout even if it has never been drawn unzoomed.
    pub(super) fn unzoomed_neighbor(&self, tab: &Tab, from: &str, dir: &str) -> Option<String> {
        let (_, mut places) = self.split_places(tab, from)?;
        let from = places.remove(places.iter().position(|(id, _)| id == from)?).1;
        nearest(from, dir, places, &self.pane_history)
    }

    /// The area of a tab, and where each of its panes is there as split, also one never drawn.
    fn split_places(&self, tab: &Tab, focused: &str) -> Option<(Bounds<Pixels>, Vec<(String, Bounds<Pixels>)>)> {
        let (context, area) = self.context_area()?;
        let frame = match context.content() {
            Some(Content::Context { pane: Some(frame), .. }) if frame.lone || tab.root.panes().len() > 1 => Some(frame),
            _ => None,
        };
        let zoom = settings::zoom();
        let (y, x) = padding(context);
        let origin = self.bounds.borrow().get(&context.id)?.origin + point(px(x * zoom), px(y * zoom));
        let bounds = Bounds::new(origin, inset(area, 2.0 * x * zoom, 2.0 * y * zoom));
        let focused = tab.root.path_to(focused)?.into_iter().collect();
        let places = tab.root.visible_blocks().into_iter().filter(|n| n.is_pane())
            .filter_map(|n| Some((n.id.clone(), block_bounds(&tab.root, bounds, &n.id, frame, &focused, zoom)?)));
        Some((bounds, places.collect()))
    }

    /// `pane.info`: where a pane is in its tab as split, also in a tab in the back or beside a zoomed
    /// pane. Pixels are those of `pane.resize`: without the zoom.
    pub(super) fn pane_info(&self, pane: &str, window: &Window) -> Result<Value, String> {
        let (Some(space), Some(tab)) = (self.model.space_of(pane), self.model.tab_of(pane)) else { return Err(format!("no pane {pane:?}")) };
        let (area, places) = self.split_places(tab, pane).ok_or("the tabs are not on screen, so no pane has a place")?;
        let at = places.iter().find(|(id, _)| id == pane).ok_or_else(|| format!("no pane {pane:?}"))?.1;
        let others: Vec<_> = places.iter().filter(|(id, _)| id != pane).cloned().collect();
        let round = |v: Pixels| (f32::from(v) / settings::zoom()).round();
        let beside = |dir: &str| nearest(at, dir, others.iter().cloned(), &[]);
        let share = |axis| split_of(&tab.root, pane, axis).and_then(|(children, at)| Some((f64::from(share(&children, at)?) * 1000.0).round() / 1000.0));
        let terminal = self.terminal_in(pane);
        let grid = terminal.as_ref().and_then(|_| {
            let path = tab.root.path_to(pane)?.into_iter().collect();
            self.displayed_size(&tab.root, tab.root.panes().len(), pane, &path, window)
        });
        Ok(json!({
            "pane": pane, "tab": tab.id, "space": space.id, "terminal": terminal, "zoomed": tab.zoomed.as_deref() == Some(pane),
            "x": round(at.left() - area.left()), "y": round(at.top() - area.top()), "width": round(at.size.width), "height": round(at.size.height),
            "tab_width": round(area.size.width), "tab_height": round(area.size.height),
            "columns": grid.map(|g| g.0), "rows": grid.map(|g| g.1),
            "share": { "width": share(Axis::Row), "height": share(Axis::Column) },
            "left": beside("left"), "right": beside("right"), "up": beside("up"), "down": beside("down"),
        }))
    }

    /// `pane.resize` with a share: the pane's side of the nearest split along the axis of `dir` takes
    /// that much of it, from its neighbor there. What it has then, as neither side goes below a twentieth.
    pub(super) fn share_pane(&mut self, pane: &str, dir: &str, wanted: f64) -> Result<Value, String> {
        let axis = match dir {
            "left" | "right" => Axis::Row,
            "up" | "down" => Axis::Column,
            _ => return Err(format!("direction must be left, right, up or down, not {dir:?}")),
        };
        if !(wanted > 0.0 && wanted < 1.0) { return Err("share is a number between 0 and 1".into()); }
        let tab = self.model.tab_of(pane).ok_or_else(|| format!("no pane {pane:?}"))?;
        let (id, root) = (tab.id.clone(), &tab.root);
        let (children, at) = split_of(root, pane, axis).ok_or(if axis == Axis::Row { "that pane has no pane left or right of it" } else { "that pane has no pane above or below it" })?;
        share(&children, at).ok_or("that split has a fixed size")?;
        let after = at + 1 < children.len() && (at == 0 || matches!(dir, "right" | "down"));
        let other = if after { at + 1 } else { at - 1 };
        let both = weight(children[at]) + weight(children[other]);
        let all: f32 = children.iter().map(|n| weight(n)).sum();
        let mine = (wanted as f32 * all).clamp(both * 0.05, both * 0.95);
        let sizes = [(children[at].id.clone(), mine), (children[other].id.clone(), both - mine)];
        let tab = self.model.tab_mut(&id).unwrap();
        for (node, weight) in sizes {
            if let Some(node) = tab.root.find_mut(&node) { node.size = Some(Span::Weight { weight }); }
        }
        self.share_tab(&id);
        let has = self.model.tab_of(pane).and_then(|tab| { let (children, at) = split_of(&tab.root, pane, axis)?; share(&children, at) });
        Ok(json!({ "share": has.map(|s| (f64::from(s) * 1000.0).round() / 1000.0) }))
    }

    /// The block tabs show in, and the area it was last drawn with.
    fn context_area(&self) -> Option<(&Node, Size<Pixels>)> {
        let context = self.shown_chrome().visible_blocks().into_iter().find(|n| matches!(n.content(), Some(Content::Context { .. })))?;
        let size = self.bounds.borrow().get(&context.id)?.size;
        (size.width > px(0.0) && size.height > px(0.0)).then_some((context, size))
    }

    /// Terminals in hidden tabs keep the size they last had on screen, so a tab shown
    /// after the window changed size draws its old screens, then jumps once the programs
    /// redraw. Once the window settles (the same at two ticks), they are sized as their
    /// panes would be, so the programs redraw out of sight.
    pub(super) fn fit_hidden_tabs(&mut self, window: &Window, cx: &App) {
        let Some((_, area)) = self.context_area() else { return };
        let cell = crate::terminal::cell_size(window);
        let now = (area, cell);
        match self.hidden_fit {
            HiddenFit::Done(g) if g == now => return,
            HiddenFit::Seen(g) if g == now => self.hidden_fit = HiddenFit::Done(now),
            _ => {
                self.hidden_fit = HiddenFit::Seen(now);
                return;
            }
        }
        let scale = window.scale_factor();
        let active = self.model.active_tab().map(|t| t.id.clone());
        for tab in self.model.tabs().filter(|t| Some(&t.id) != active.as_ref()) {
            for pane in tab.shown().panes() {
                if let Some(t) = self.terms.get(&pane.id)
                    && let Some((cols, rows)) = self.shown_size(tab, &pane.id, window)
                {
                    t.view.read(cx).fit(cols, rows, cell, scale);
                }
            }
        }
    }
}
