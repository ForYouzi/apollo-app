//! App-owned drag gestures of panes and tabs, independent of header mods: a pane by its grip or its
//! header, and a tab out of the tab bar over the panes.
use super::*;
use crate::layout::Edge;

#[derive(Clone, PartialEq)]
enum Dragged {
    Grip(String),
    /// By the free part of its header. It is a click until the pointer leaves that row.
    Header(String, f32),
    /// The tab bar has the pointer until it is over the panes.
    Tab(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// Beside this pane, or in its place.
    Pane(String, Option<Edge>),
    /// Beside all panes of the tab.
    All(Edge),
}

pub(super) struct PaneDrag {
    what: Dragged,
    /// The shown tab where a pane is dragged.
    tab: Option<String>,
    down: Point<Pixels>,
    at: Point<Pixels>,
    moving: bool,
    /// Escape ended it. The button is still down: letting it go means nothing any more, not even to a tab bar.
    over: bool,
    target: Option<Place>,
}

impl PaneDrag {
    #[cfg(test)]
    pub(super) fn is_moving(&self) -> bool { self.moving }

    #[cfg(test)]
    pub(super) fn has_place(&self) -> bool { self.target.is_some() }

    fn pane(&self) -> Option<&str> {
        match &self.what { Dragged::Grip(pane) | Dragged::Header(pane, _) => Some(pane), Dragged::Tab(_) => None }
    }
}

/// The outer quarter of a pane chooses its nearest edge; the middle swaps.
fn drop_zone(bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<Option<Edge>> {
    if !bounds.contains(&at) || bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return None;
    }
    let x = f32::from(at.x - bounds.origin.x) / f32::from(bounds.size.width);
    let y = f32::from(at.y - bounds.origin.y) / f32::from(bounds.size.height);
    let (distance, edge) = [(x, Edge::Left), (1. - x, Edge::Right), (y, Edge::Top), (1. - y, Edge::Bottom)]
        .into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    Some((distance < 0.25).then_some(edge))
}

/// So close to the edge of the tab, it is about all panes.
const OUTER: f32 = 24.;

fn outer_edge(bounds: Bounds<Pixels>, at: Point<Pixels>) -> Option<Edge> {
    let (x, y) = (at.x - bounds.origin.x, at.y - bounds.origin.y);
    [(x, Edge::Left), (bounds.size.width - x, Edge::Right), (y, Edge::Top), (bounds.size.height - y, Edge::Bottom)]
        .into_iter().filter(|(distance, _)| bounds.contains(&at) && *distance < settings::z(OUTER))
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)).map(|(_, edge)| edge)
}

fn half(mut b: Bounds<Pixels>, edge: Option<Edge>) -> Bounds<Pixels> {
    match edge {
        Some(Edge::Left) => b.size.width /= 2.,
        Some(Edge::Right) => { b.size.width /= 2.; b.origin.x += b.size.width; }
        Some(Edge::Top) => b.size.height /= 2.,
        Some(Edge::Bottom) => { b.size.height /= 2.; b.origin.y += b.size.height; }
        None => {}
    }
    b
}

/// The top row of a pane without a top header.
const STRIP: f32 = 18.;

fn top_strip(mut bounds: Bounds<Pixels>, row: f32, at: Point<Pixels>) -> bool {
    bounds.size.height = bounds.size.height.min(settings::z(row));
    bounds.contains(&at)
}

fn inherited_movable(root: &Node, id: &str) -> Option<bool> {
    root.path_to(id)?.iter().rev().find_map(|id| root.find(id)?.movable)
}

impl AppWindow {
    pub(super) fn pane_movable(&self, pane: &str) -> bool {
        let Some(tab) = self.model.active_tab() else { return false };
        if tab.zoomed.is_some() || tab.root.panes().len() < 2 || !tab.root.find(pane).is_some_and(Node::is_pane) {
            return false;
        }
        let owner = self.shown_chrome().visible_blocks().into_iter().find(|n| matches!(n.content(), Some(Content::Context { .. })));
        inherited_movable(&tab.root, pane)
            .or_else(|| owner.and_then(|n| inherited_movable(self.shown_chrome(), &n.id)))
            .unwrap_or(true)
    }

    pub(super) fn pane_grip(&self, pane: &str, header: Option<f32>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = header.unwrap_or(STRIP).max(STRIP);
        self.pane_grip_rows.borrow_mut().insert(pane.to_owned(), row);
        if !self.pane_movable(pane) { return None; }
        let dragging = self.pane_drag.as_ref().is_some_and(|d| d.what == Dragged::Grip(pane.to_owned()));
        if self.pane_grip_hover.as_deref() != Some(pane) && !dragging { return None; }
        let pane = pane.to_owned();
        Some(div().id(SharedString::from(format!("grip-{pane}")))
            .absolute().top(settings::z((row - 18.) / 2.)).left(relative(0.5)).ml(-settings::z(14.))
            .w(settings::z(28.)).h(settings::z(18.)).rounded(settings::z(4.))
            .bg(c("background").opacity(0.85))
            .hover(|s| s.bg(c("hover")))
            .flex().flex_col().items_center().justify_center().gap(settings::z(3.)).occlude()
            .group("pane-grip")
            .cursor(if dragging { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                this.pane_press(Dragged::Grip(pane.clone()), ev.position, cx);
                cx.stop_propagation();
            }))
            .children((0..2).map(|_| div().flex().gap(settings::z(3.)).children((0..3).map(|_| div().size(settings::z(2.)).rounded_full()
                .bg(if dragging { c("foreground") } else { c("dim") })
                .group_hover("pane-grip", |s| s.bg(c("foreground")))))))
            .into_any_element())
    }

    fn pane_hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let hovered = self.model.active_tab().and_then(|tab| {
            let bounds = self.bounds.borrow();
            let rows = self.pane_grip_rows.borrow();
            tab.shown().visible_blocks().into_iter().find_map(|n| {
                let b = bounds.get(&n.id)?;
                let row = rows.get(&n.id).copied().unwrap_or(STRIP);
                (self.pane_movable(&n.id) && top_strip(*b, row, at)).then(|| n.id.clone())
            })
        });
        if hovered != self.pane_grip_hover {
            self.pane_grip_hover = hovered;
            cx.notify();
        }
    }

    /// On the header of a pane, where no button took it.
    pub(super) fn header_press(&mut self, pane: &str, row: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.pane_press(Dragged::Header(pane.to_owned(), row), at, cx);
    }

    fn pane_press(&mut self, what: Dragged, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut drag = PaneDrag { what, tab: None, down: at, at, moving: false, over: false, target: None };
        if drag.pane().is_some_and(|pane| !self.pane_movable(pane)) { return; }
        drag.tab = self.model.active_tab().map(|tab| tab.id.clone());
        self.pane_drag = Some(drag);
        cx.notify();
    }

    /// `tab.drag`: the button went down on this tab of a tab bar.
    pub(super) fn tab_press(&mut self, tab: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.model.tab(tab).is_none() { return Err(format!("no tab {tab:?}")); }
        self.pane_press(Dragged::Tab(tab.to_owned()), self.pointer, cx);
        Ok(())
    }

    /// The pointer rests on another tab of the bar: that comes to the front, if this one is still dragged.
    pub(super) fn tab_rest(&mut self, tab: &str, on: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane_drag.as_ref().is_some_and(|d| !d.over && d.what == Dragged::Tab(tab.to_owned())) { self.run("tab.select", json!({ "id": on }), window, cx); }
    }

    /// Escape ended a drag, and the button went up where this window didn't hear it.
    pub(super) fn forget_pane_drag(&mut self, cx: &mut Context<Self>) {
        if self.pane_drag.as_ref().is_some_and(|d| d.over) { self.cancel_pane_drag(cx); }
    }

    pub(super) fn pane_dragged(&self) -> bool { self.pane_drag.as_ref().is_some_and(|d| !d.over) }

    /// The panes of the shown tab, as far as they are on the screen.
    fn panes_area(&self) -> Option<Bounds<Pixels>> {
        let tab = self.model.active_tab().filter(|_| self.shows_tab())?;
        self.bounds.borrow().get(&tab.shown().id).copied()
    }

    fn pane_target(&self, at: Point<Pixels>) -> Option<Place> {
        let d = self.pane_drag.as_ref()?;
        let (tab, area) = (self.model.active_tab()?, self.panes_area()?);
        let pane = d.pane();
        match &d.what {
            Dragged::Tab(id) => if self.model.tab(id).is_none() || *id == tab.id || self.why_not_merge(id, &tab.id).is_some() { return None; },
            _ => if d.tab.as_ref() != Some(&tab.id) || tab.zoomed.is_some() { return None; },
        }
        let bounds = self.bounds.borrow();
        // A small move on its own header is no wish to go to the edge above it.
        let row = pane.and_then(|pane| Some(top_strip(*bounds.get(pane)?, self.pane_grip_rows.borrow().get(pane).copied().unwrap_or(STRIP).max(OUTER), at)));
        if let Some(edge) = outer_edge(area, at).filter(|_| row != Some(true)) {
            return pane.is_none_or(|pane| !is_outermost(&tab.root, pane, edge)).then_some(Place::All(edge));
        }
        tab.shown().visible_blocks().into_iter().filter(|n| n.is_pane() && Some(n.id.as_str()) != pane)
            .find_map(|n| Some(Place::Pane(n.id.clone(), drop_zone(*bounds.get(&n.id)?, at)?)))
            // A tab trades places with nobody.
            .map(|place| match place { Place::Pane(id, None) if pane.is_none() => Place::Pane(id, Some(Edge::Right)), place => place })
    }

    fn pane_move(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        let area = self.panes_area();
        let Some(d) = self.pane_drag.as_mut() else { return };
        if !pressed {
            self.cancel_pane_drag(cx);
            return;
        }
        if d.over { return; }
        d.at = at;
        let far = (at.x - d.down.x).abs().max((at.y - d.down.y).abs()) >= settings::z(4.);
        let was = d.moving;
        d.moving = match &d.what {
            Dragged::Grip(_) => d.moving || far,
            Dragged::Header(pane, row) => d.moving || self.bounds.borrow().get(pane).is_some_and(|b| !top_strip(*b, *row, at)),
            // Back over the bar, that one has it again.
            Dragged::Tab(_) => far && area.is_some_and(|area| area.contains(&at)),
        };
        if !d.moving && !was { return; }
        let target = d.moving.then(|| self.pane_target(at)).flatten();
        self.pane_drag.as_mut().unwrap().target = target;
        cx.notify();
    }

    /// Escape: all stays as it was.
    pub(super) fn stop_pane_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.pane_drag { (drag.over, drag.moving, drag.target) = (true, false, None); }
        cx.notify();
    }

    pub(super) fn cancel_pane_drag(&mut self, cx: &mut Context<Self>) {
        if self.pane_drag.take().is_some() {
            cx.notify();
        }
    }

    fn pane_release(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = self.pane_target(at);
        let Some(d) = self.pane_drag.take() else { return false };
        cx.notify();
        if d.over { return true; }
        if !d.moving {
            // A click on a header, or something in the tab bar: that is theirs.
            return matches!(d.what, Dragged::Grip(_));
        }
        match (&d.what, target) {
            (_, None) => {}
            (Dragged::Tab(tab), Some(place)) => {
                let (to, edge) = match place {
                    Place::Pane(pane, edge) => (Some(pane), edge.unwrap_or(Edge::Right)),
                    Place::All(edge) => (self.model.active_tab().map(|tab| tab.id.clone()), edge),
                };
                let place = match edge { Edge::Left => "left", Edge::Right => "right", Edge::Top => "up", Edge::Bottom => "down" };
                self.run("tab.merge", json!({ "id": tab, "to": to, "place": place }), window, cx);
            }
            (Dragged::Grip(pane) | Dragged::Header(pane, _), Some(place)) => if let Err(why) = self.require_document(shared::on(pane)) {
                self.command_error("pane.move", &why, window, cx);
            } else if self.pane_movable(pane) {
                match place {
                    Place::Pane(target, edge) => if self.model.move_pane(pane, &target, edge) {
                        match edge { Some(edge) => self.share_move(pane, &target, edge), None => self.share_swap(pane, &target) }
                    },
                    Place::All(edge) => if let Some(tab) = self.model.move_to_edge(pane, edge) { self.share_tab(&tab); },
                }
                self.sync(window, cx);
            },
        }
        cx.defer_in(window, |this, window, cx| this.restore_focus(window, cx));
        true
    }

    /// What the pointer says while a tab is over the panes.
    pub(super) fn drag_label(&self) -> Option<(String, Option<String>)> {
        let d = self.pane_drag.as_ref().filter(|d| d.moving)?;
        let Dragged::Tab(id) = &d.what else { return None };
        let to = self.model.active_tab()?;
        let more = self.why_not_merge(id, &to.id).or_else(|| d.target.as_ref().and_then(|_| self.goes_with(id, &to.id)));
        Some((self.tab_title(self.model.tab(id)?), more))
    }

    pub(super) fn pane_drag_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let moving = self.pane_drag.as_ref().is_some_and(|d| d.moving || !d.over && matches!(d.what, Dragged::Grip(_)));
        let preview = self.pane_drag.as_ref().and_then(|d| d.target.as_ref()).and_then(|place| {
            let b = match place {
                Place::Pane(id, edge) => half(*self.bounds.borrow().get(id)?, *edge),
                Place::All(edge) => half(self.panes_area()?, Some(*edge)),
            };
            Some(div().absolute().left(b.origin.x).top(b.origin.y).w(b.size.width).h(b.size.height)
                .bg(c("accent").opacity(0.18)).border_2().border_color(c("accent")).into_any_element())
        });
        let label = self.drag_label().zip(self.pane_drag.as_ref()).map(|((name, more), d)| {
            // Below the pointer and right of it, but never out of the window.
            let (wide, high) = (settings::z(320.), settings::z(if more.is_some() { 56. } else { 36. }));
            let by = settings::z(14.);
            let end = self.panes_area().map_or(d.at, |area| area.bottom_right());
            let x = if d.at.x + by + wide > end.x { (end.x - wide).max(px(0.)) } else { d.at.x + by };
            let y = if d.at.y + by + high > end.y { d.at.y - by - high } else { d.at.y + by };
            div().absolute().left(x).top(y).max_w(wide)
                .px(settings::z(10.)).py(settings::z(6.)).rounded(settings::z(7.)).border_1().border_color(c("border")).bg(c("popover")).shadow_md()
                .flex().flex_col().gap(settings::z(2.)).text_size(settings::z(13.)).text_color(c("foreground"))
                .child(div().truncate().child(name))
                .children(more.map(|more| div().text_color(c("muted")).child(more)))
        });
        let this = cx.entity().downgrade();
        div().id("pane-drag-layer").absolute().inset_0()
            .when(moving, |d| d.occlude().cursor(CursorStyle::ClosedHand))
            .children(preview).children(label).child(canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = t.update(cx, |this, cx| {
                            this.pane_hover(ev.position, cx);
                            this.pane_move(ev.position, ev.pressed_button == Some(MouseButton::Left), cx);
                        });
                    }
                });
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && ev.button == MouseButton::Left
                        && t.update(cx, |this, cx| this.pane_release(ev.position, window, cx)).unwrap_or(false)
                    { cx.stop_propagation(); }
                });
            },
        ).absolute().size_full()).into_any_element()
    }
}

/// Whether the pane has all of this edge of the tab already.
fn is_outermost(root: &Node, pane: &str, edge: Edge) -> bool {
    let axis = if matches!(edge, Edge::Left | Edge::Right) { crate::layout::Axis::Row } else { crate::layout::Axis::Column };
    let mut node = root;
    while let [only] = node.children() { node = only; }
    let all = node.children();
    node.axis() == Some(axis) && if matches!(edge, Edge::Left | Edge::Top) { all.first() } else { all.last() }.is_some_and(|node| node.id == pane)
}

#[cfg(test)]
mod tests {
    use super::{STRIP, drop_zone, inherited_movable, is_outermost, outer_edge, top_strip};
    use crate::layout::{Axis, Content, Edge, Node};
    use gpui::{Bounds, point, px, size};
    #[test]
    fn zones_are_relative_to_the_pane_and_outside_cancels() {
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        for (x, y, expected) in [(500., 400., Some(None)), (110., 400., Some(Some(Edge::Left))),
            (890., 400., Some(Some(Edge::Right))), (500., 210., Some(Some(Edge::Top))),
            (500., 590., Some(Some(Edge::Bottom))), (99., 400., None)] {
            assert_eq!(drop_zone(b, point(px(x), px(y))), expected);
        }
    }
    #[test]
    fn close_to_the_edge_of_the_tab_it_is_about_all_panes() {
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        for (x, y, expected) in [(500., 400., None), (110., 400., Some(Edge::Left)), (880., 400., Some(Edge::Right)), (500., 210., Some(Edge::Top)),
            (500., 590., Some(Edge::Bottom)), (130., 400., None), (99., 400., None), (102., 210., Some(Edge::Left))] {
            assert_eq!(outer_edge(b, point(px(x), px(y))), expected, "{x} {y}");
        }
    }
    #[test]
    fn a_pane_that_has_the_edge_alone_cannot_go_there() {
        let pane = |id: &str| Node::block(id, Content::Terminal { terminal: id.into() });
        let column = Node::container("c", Axis::Column, vec![pane("b"), pane("d")]);
        let root = Node::container("root", Axis::Row, vec![pane("a"), column.clone()]);
        for (id, edge, is) in [("a", Edge::Left, true), ("a", Edge::Right, false), ("a", Edge::Top, false), ("b", Edge::Right, false), ("b", Edge::Top, false)] {
            assert_eq!(is_outermost(&root, id, edge), is, "{id} {edge:?}");
        }
        assert!(is_outermost(&Node::container("root", Axis::Row, vec![column]), "d", Edge::Bottom));
    }
    #[test]
    fn hover_strip_is_only_the_panes_top_edge() {
        let b = Bounds::new(point(px(100.), px(200.)), size(px(800.), px(400.)));
        assert!(top_strip(b, STRIP, point(px(110.), px(201.))));
        assert!(!top_strip(b, STRIP, point(px(110.), px(250.))));
        assert!(!top_strip(b, STRIP, point(px(99.), px(201.))));
        assert!(!top_strip(b, STRIP, point(px(500.), px(199.))));
        // A 40px top header is the whole row.
        assert!(top_strip(b, 40., point(px(110.), px(235.))));
        assert!(!top_strip(b, 40., point(px(110.), px(245.))));
    }
    #[test]
    fn movable_uses_the_nearest_explicit_ancestor() {
        let mut root = Node::container("root", Axis::Row, vec![Node::container("inner", Axis::Column,
            vec![Node::block("pane", Content::Terminal { terminal: "t1".into() })])]);
        assert_eq!(inherited_movable(&root, "pane"), None);
        root.movable = Some(false);
        assert_eq!(inherited_movable(&root, "pane"), Some(false));
        root.find_mut("inner").unwrap().movable = Some(true);
        assert_eq!(inherited_movable(&root, "pane"), Some(true));
    }
}
