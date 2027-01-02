//! App-owned drag gestures of panes and tabs, independent of header mods: a pane by its grip or its
//! header, also to another tab, and a tab out of the tab bar over the panes. A tab bar is a mod: it says
//! which tab the pointer is over (`pane.drag`), and the rest is here.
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
    /// On a tab of the bar: right of its active pane.
    Tab(String),
    /// Beside the tabs of the bar: a tab of its own.
    New,
}

/// What a tab bar says for the free part beside its tabs.
const NEW: &str = "new";
/// A tab comes to the front when the pointer rests on it this long with something in the hand.
pub(super) const REST: Duration = Duration::from_millis(300);

/// A tab that is only looked at during a drag, and how all was before.
struct Peek {
    space: Option<String>,
    /// Of the space of that tab: its id, and its tab in front.
    of: (String, Option<String>),
    tab: String,
    zoomed: Option<String>,
    history: Vec<String>,
    agent: Option<String>,
}

pub(super) struct PaneDrag {
    what: Dragged,
    /// The tab where the drag began.
    tab: Option<String>,
    /// Where the pointer is in a tab bar: a tab, or `NEW`.
    bar: Option<String>,
    peek: Option<Peek>,
    /// What had the keyboard before the first tab came up. It keeps it until the drop.
    focus: Option<FocusHandle>,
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
        tab.root.panes().len() > 1 && self.pane_draggable(pane)
    }

    /// One that is alone in its tab can go to another one.
    fn pane_draggable(&self, pane: &str) -> bool {
        let Some(tab) = self.model.active_tab() else { return false };
        if tab.zoomed.is_some() || !tab.root.find(pane).is_some_and(Node::is_pane) { return false; }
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
        let mut drag = PaneDrag { what, tab: None, bar: None, peek: None, focus: None, down: at, at, moving: false, over: false, target: None };
        if drag.pane().is_some_and(|pane| !self.pane_draggable(pane)) { return; }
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
        if self.pane_drag.as_ref().is_some_and(|d| !d.over && d.what == Dragged::Tab(tab.to_owned())) { self.peek_tab(on, window, cx); }
    }

    /// `pane.drag`: where the pointer is in a tab bar while a pane is dragged. `leave`: it left that.
    pub(super) fn pane_over(&mut self, over: &str, leave: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pane_drag.as_mut().filter(|d| !d.over && d.pane().is_some()) else { return };
        // The next tab can say that it has the pointer before the last one says that it lost it.
        if leave && d.bar.as_deref() != Some(over) { return; }
        d.bar = (!leave).then(|| over.to_owned());
        let at = d.at;
        let target = d.moving.then(|| self.pane_target(at)).flatten();
        self.pane_drag.as_mut().unwrap().target = target;
        cx.notify();
        if leave || over == NEW { return; }
        let tab = over.to_owned();
        self.resting = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.pane_drag.as_ref().is_some_and(|d| !d.over && d.bar.as_deref() == Some(&tab)) { this.peek_tab(&tab, window, cx); }
            });
        }));
    }

    /// Shows a tab with all its panes while something is dragged. Nothing else knows of it, and `end_peek` takes it back.
    fn peek_tab(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The press on a header or a tab bar took the keyboard from the pane that had it.
        let pane = self.focused_pane.as_deref().filter(|_| self.focus.is_focused(window) && self.focused_block.is_none()).and_then(|pane| self.pane_focus(pane, cx));
        if let Some(d) = self.pane_drag.as_mut().filter(|d| d.focus.is_none()) { d.focus = pane.or_else(|| window.focused(cx)); }
        self.take_peek();
        let front = self.model.active_tab().map(|tab| tab.id.clone());
        if front.as_deref() != Some(tab) && let Some((space, one)) = self.model.spaces.iter().find_map(|space| Some((space, space.tab(tab)?))) {
            let peek = Peek { space: self.model.active.clone(), of: (space.id.clone(), space.active.clone()), tab: tab.to_owned(), zoomed: one.zoomed.clone(), history: self.pane_history.clone(), agent: self.agent.clone() };
            let Some(d) = self.pane_drag.as_mut() else { return };
            d.peek = Some(peek);
            let settled = one.settled;
            self.model.select_tab(tab);
            // One that is put away stays that, until an agent in it needs the person.
            if let Some(tab) = self.model.tab_mut(tab) { (tab.zoomed, tab.settled) = (None, settled); }
        }
        self.sync(window, cx);
        // Its panes are at their places once they are drawn.
        cx.notify();
    }

    /// Something else changed during a drag: the place is where the pointer is, if it still is one.
    pub(super) fn look_again(&mut self) {
        let Some(at) = self.pane_drag.as_ref().filter(|d| d.moving).map(|d| d.at) else { return };
        let target = self.pane_target(at);
        if let Some(d) = &mut self.pane_drag { d.target = target; }
    }

    /// Whether the tab in front is only looked at.
    pub(super) fn is_peeking(&self) -> bool { self.pane_drag.as_ref().is_some_and(|d| d.peek.is_some()) }

    /// The machines that a drag is about: of what is in the hand, and its programs, where it began, what is looked at
    /// and where it would go. Their names are in all it holds.
    fn drag_machines(&self) -> HashSet<String> {
        let Some(d) = self.pane_drag.as_ref().filter(|d| !d.over) else { return HashSet::new() };
        let place = match &d.target { Some(Place::Pane(id, _) | Place::Tab(id)) => Some(id.clone()), _ => None };
        let (id, programs) = match &d.what {
            Dragged::Grip(pane) | Dragged::Header(pane, _) => (pane, self.model.address_of(pane).into_iter().collect()),
            Dragged::Tab(tab) => (tab, self.model.tab(tab).map(|tab| model::addresses(&tab.root)).unwrap_or_default()),
        };
        [Some(id.clone()), d.tab.clone(), d.bar.clone(), d.peek.as_ref().map(|peek| peek.tab.clone()), place].into_iter().flatten()
            .chain(programs).filter_map(|id| Some(shared::on(&id)?.to_owned())).collect()
    }

    /// Ends a drag as Escape does when a machine of it isn't this one any more: what it holds could be another
    /// pane then. Before the new names count, as all goes back by the old ones.
    pub(super) fn drag_meets_names(&mut self, names: &HashMap<String, String>, is_there: impl Fn(&str) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        let same = |name: &String| is_there(name) && self.machine_names.iter().find(|(_, one)| *one == name).is_none_or(|(id, _)| names.get(id) == Some(name));
        if !self.drag_machines().iter().all(same) { self.stop_pane_drag(window, cx); }
    }

    /// A key while a tab is only looked at. What is typed goes to the terminal that had the keyboard before, which isn't
    /// drawn now. A shortcut ends the drag, and only one of the app itself is carried out, as `run_key` does it.
    pub(super) fn key_at_peek(&mut self, event: &gpui::KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A field that is still drawn kept the keyboard.
        if !self.is_peeking() || !self.focus.is_focused(window) || event.keystroke.key == "escape" || event.keystroke.is_modifier_key() { return false; }
        let (commands, more) = early_keys::commands_of(event, Some("Terminal"), cx);
        let command = commands.into_iter().flatten().next();
        if command.is_some() || more {
            self.stop_pane_drag(window, cx);
            return !command.is_some_and(|name| early_keys::is_of_the_app(&name));
        }
        let holder = self.pane_drag.as_ref().and_then(|d| d.focus.as_ref());
        let Some(view) = self.terms.values().find(|t| Some(&t.focus) == holder).map(|t| t.view.clone()) else { return false };
        let key = KeyDownEvent { keystroke: event.keystroke.clone(), is_held: false, prefer_character_input: false };
        view.update(cx, |view, cx| view.key_down(&key, window, cx));
        true
    }

    /// The model as it was before a tab was only looked at. What is gone meanwhile stays gone.
    pub(super) fn take_peek(&mut self) {
        let Some(peek) = self.pane_drag.as_mut().and_then(|d| d.peek.take()) else { return };
        if let Some(space) = self.model.space_mut(&peek.of.0) && peek.of.1.as_ref().is_none_or(|tab| space.tab(tab).is_some()) { space.active.clone_from(&peek.of.1); }
        if let Some(tab) = self.model.tab_mut(&peek.tab) {
            tab.zoomed = peek.zoomed.clone().filter(|pane| tab.root.find(pane).is_some());
        }
        if peek.space.as_ref().is_none_or(|space| self.model.space(space).is_some()) { self.model.active.clone_from(&peek.space); }
        (self.pane_history, self.agent) = (peek.history, peek.agent);
    }

    /// The tab where the drag began is in front again, and the keyboard is where it was.
    fn end_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.resting = None;
        self.take_peek();
        let Some(focus) = self.pane_drag.as_mut().and_then(|d| d.focus.take()) else { return };
        self.sync(window, cx);
        focus.focus(window, cx);
    }

    /// A drag is over and nothing was dropped: the pane that lost the keyboard to the press has it again.
    fn give_keyboard_back(&mut self, window: &mut Window, cx: &mut Context<Self>) { if self.focus.is_focused(window) { self.restore_focus(window, cx); } }

    /// Escape ended a drag, and the button went up where this window didn't hear it.
    pub(super) fn forget_pane_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane_drag.as_ref().is_some_and(|d| d.over) { self.cancel_pane_drag(window, cx); }
    }

    pub(super) fn pane_dragged(&self) -> bool { self.pane_drag.as_ref().is_some_and(|d| !d.over) }

    /// The pane that is dragged now, for tab bars.
    pub(super) fn pane_in_hand(&self) -> Option<&str> { self.pane_drag.as_ref().filter(|d| d.moving && !d.over)?.pane() }

    /// The panes of the shown tab, as far as they are on the screen.
    fn panes_area(&self) -> Option<Bounds<Pixels>> {
        let tab = self.model.active_tab().filter(|_| self.shows_tab())?;
        self.bounds.borrow().get(&tab.shown().id).copied()
    }

    /// The tab that the pointer is about: the shown one, or one of the bar.
    fn about_tab(&self, d: &PaneDrag) -> Option<&Tab> {
        if self.panes_area().is_some_and(|area| area.contains(&d.at)) { return self.model.active_tab(); }
        self.model.tab(d.bar.as_deref()?)
    }

    /// Why the pane in the hand can't go where the pointer is, for a person.
    fn why_not_there(&self, d: &PaneDrag) -> Option<String> {
        let pane = d.pane()?;
        self.model.tab_of(pane)?;
        if let Some(tab) = self.about_tab(d) { return self.why_not_move(pane, shared::on(&tab.id)); }
        // A tab of its own is on the machine where it runs.
        (d.bar.as_deref() == Some(NEW)).then(|| self.why_not_move(pane, shared::on(&self.at_home(pane)))).flatten()
    }

    fn pane_target(&self, at: Point<Pixels>) -> Option<Place> {
        let d = self.pane_drag.as_ref()?;
        // It closed: what shows now was not chosen.
        if d.peek.as_ref().is_some_and(|peek| self.model.tab(&peek.tab).is_none()) { return None; }
        let pane = d.pane();
        let area = self.panes_area().filter(|area| area.contains(&at));
        if let Some(pane) = pane {
            let own = self.model.tab_of(pane)?;
            let alone = own.root.panes().len() == 1;
            if self.why_not_there(d).is_some() { return None; }
            if area.is_none() {
                return match d.bar.as_deref()? {
                    NEW => (!alone || self.is_shown_from_elsewhere(pane)).then_some(Place::New),
                    tab => (*tab != own.id && self.model.tab(tab).is_some()).then(|| Place::Tab(tab.to_owned())),
                };
            }
            if alone && self.model.active_tab()?.id == own.id { return None; }
        }
        let (tab, area) = (self.model.active_tab()?, area?);
        if let Dragged::Tab(id) = &d.what && (self.model.tab(id).is_none() || *id == tab.id || self.why_not_merge(id, &tab.id).is_some()) { return None; }
        // In another tab it has no place yet.
        let pane = pane.filter(|pane| tab.root.find(pane).is_some());
        let bounds = self.bounds.borrow();
        // A small move on its own header is no wish to go to the edge above it.
        let row = pane.and_then(|pane| Some(top_strip(*bounds.get(pane)?, self.pane_grip_rows.borrow().get(pane).copied().unwrap_or(STRIP).max(OUTER), at)));
        if let Some(edge) = outer_edge(area, at).filter(|_| row != Some(true)) {
            return pane.is_none_or(|pane| !is_outermost(&tab.root, pane, edge)).then_some(Place::All(edge));
        }
        tab.shown().visible_blocks().into_iter().filter(|n| n.is_pane() && Some(n.id.as_str()) != pane)
            .find_map(|n| Some(Place::Pane(n.id.clone(), drop_zone(*bounds.get(&n.id)?, at)?)))
            // Nobody in another tab trades places with it, nor with a tab.
            .map(|place| match place { Place::Pane(id, None) if pane.is_none() => Place::Pane(id, Some(Edge::Right)), place => place })
    }

    fn pane_move(&mut self, at: Point<Pixels>, pressed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.panes_area();
        let Some(d) = self.pane_drag.as_mut() else { return };
        if !pressed {
            self.cancel_pane_drag(window, cx);
            return;
        }
        if d.over { return; }
        d.at = at;
        if area.is_some_and(|area| area.contains(&at)) { d.bar = None; }
        let far = (at.x - d.down.x).abs().max((at.y - d.down.y).abs()) >= settings::z(4.);
        let was = d.moving;
        d.moving = match &d.what {
            Dragged::Grip(_) => d.moving || far,
            Dragged::Header(pane, row) => d.moving || self.bounds.borrow().get(pane).is_some_and(|b| !top_strip(*b, *row, at)),
            // Back over the bar, that one has it again.
            Dragged::Tab(_) => far && area.is_some_and(|area| area.contains(&at)),
        };
        let (moving, pane) = (d.moving, d.pane().is_some());
        if d.peek.as_ref().is_some_and(|peek| self.model.tab(&peek.tab).is_none()) { self.end_peek(window, cx); }
        if !moving && !was { return; }
        // The bar marks the tab under the pointer from now on.
        if moving != was && pane { self.publish(cx); }
        let d = self.pane_drag.as_ref().unwrap();
        let target = d.moving.then(|| self.pane_target(at)).flatten();
        self.pane_drag.as_mut().unwrap().target = target;
        cx.notify();
    }

    /// Escape: all stays as it was.
    pub(super) fn stop_pane_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_peek(window, cx);
        self.give_keyboard_back(window, cx);
        if let Some(drag) = &mut self.pane_drag { (drag.over, drag.moving, drag.target) = (true, false, None); }
        self.publish(cx);
        cx.notify();
    }

    fn cancel_pane_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_peek(window, cx);
        if self.pane_drag.take().is_some() {
            self.give_keyboard_back(window, cx);
            self.publish(cx);
            cx.notify();
        }
    }

    /// The same as `pane.move`, and with an edge of all of the tab the second half of it, in one write.
    fn drop_in(&mut self, pane: &str, to: &str, place: &str, all: Option<Edge>, window: &mut Window, cx: &mut Context<Self>) {
        match self.move_pane(&json!({ "pane": pane, "to": to, "place": if to == "tab" { Value::Null } else { place.into() } })) {
            Ok(moved) => if let Some(edge) = all && let Some(pane) = moved["pane"].as_str() && let Some(tab) = self.model.move_to_edge(pane, edge) { self.share_tab(&tab); },
            Err(why) => self.command_error("pane.move", &why, window, cx),
        }
        self.sync(window, cx);
    }

    fn pane_release(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = self.pane_target(at);
        let front = self.model.active_tab().map(|tab| tab.id.clone());
        // All is as it was first. What is dropped brings its tab to the front.
        if target.is_some() { self.take_peek(); self.resting = None; } else { self.end_peek(window, cx); }
        let Some(d) = self.pane_drag.take() else { return false };
        self.publish(cx);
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
                    Place::All(edge) => (front, edge),
                    Place::Tab(_) | Place::New => return true,
                };
                self.run("tab.merge", json!({ "id": tab, "to": to, "place": side_of(edge) }), window, cx);
            }
            (Dragged::Grip(pane) | Dragged::Header(pane, _), Some(place)) => {
                let here = self.model.tab_of(pane).map(|tab| tab.id.clone()) == front;
                match place {
                    Place::Tab(tab) => self.drop_in(pane, &tab, "right", None, window, cx),
                    Place::New => self.drop_in(pane, "tab", "right", None, window, cx),
                    Place::Pane(target, edge) if !here => self.drop_in(pane, &target, side_of(edge.unwrap_or(Edge::Right)), None, window, cx),
                    Place::All(edge) if !here => if let Some(tab) = front { self.drop_in(pane, &tab, "right", Some(edge), window, cx); },
                    Place::Pane(target, edge) => if self.model.move_pane(pane, &target, edge) {
                        match edge { Some(edge) => self.share_move(pane, &target, edge), None => self.share_swap(pane, &target) }
                        self.sync(window, cx);
                    },
                    Place::All(edge) => if let Some(tab) = self.model.move_to_edge(pane, edge) { self.share_tab(&tab); self.sync(window, cx); },
                }
            }
        }
        cx.defer_in(window, |this, window, cx| this.restore_focus(window, cx));
        true
    }

    /// What a pane is called, as its header says it.
    fn pane_called(&self, pane: &str) -> Option<String> {
        let node = self.model.tab_of(pane)?.root.find(pane)?;
        Some(match node.terminal() {
            Some(terminal) => self.names_of(terminal).short,
            None => node.title.clone().or_else(|| match node.content() { Some(Content::Mod { name, .. }) => Some(name.clone()), _ => None })?,
        })
    }

    /// Where the pane in the hand goes, for a person.
    fn place_called(&self, d: &PaneDrag) -> Option<String> {
        let beside = |pane: &str, edge: Edge| Some(format!("{} {}", word_of(edge), self.pane_called(pane)?));
        match d.target.as_ref()? {
            Place::Pane(pane, Some(edge)) => beside(pane, *edge),
            Place::Pane(pane, None) => Some(format!("trades places with {}", self.pane_called(pane)?)),
            Place::All(edge) => Some(format!("{} all of this tab", word_of(*edge))),
            Place::Tab(tab) => beside(&self.model.tab(tab)?.focused_pane()?, Edge::Right),
            Place::New => Some("a tab of its own".into()),
        }
    }

    /// What the pointer says while a tab or a pane is dragged: its name, and where it goes or why it can't.
    pub(super) fn drag_label(&self) -> Option<(String, Option<String>)> {
        let d = self.pane_drag.as_ref().filter(|d| d.moving)?;
        let Dragged::Tab(id) = &d.what else {
            let pane = d.pane()?;
            let own = self.model.tab_of(pane)?;
            // With the last pane of its last tab a space goes, too.
            let goes = d.target.as_ref().filter(|_| own.root.panes().len() == 1).and_then(|_| self.goes_with(&own.id, &self.about_tab(d)?.id));
            let place = self.place_called(d).map(|place| goes.map_or(place.clone(), |goes| format!("{place}. {goes}")));
            return Some((self.pane_called(pane)?, self.why_not_there(d).or(place)));
        };
        let to = self.model.active_tab()?;
        let more = self.why_not_merge(id, &to.id).or_else(|| d.target.as_ref().and_then(|_| self.goes_with(id, &to.id)));
        Some((self.tab_title(self.model.tab(id)?), more))
    }

    pub(super) fn pane_drag_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        // A tab bar has to hear where the pointer is, so only the panes are covered.
        let over_panes = |at: Point<Pixels>| self.panes_area().is_some_and(|area| area.contains(&at));
        let moving = self.pane_drag.as_ref().is_some_and(|d| if d.moving { over_panes(d.at) } else { !d.over && matches!(d.what, Dragged::Grip(_)) });
        let preview = self.pane_drag.as_ref().and_then(|d| d.target.as_ref()).and_then(|place| {
            let b = match place {
                Place::Pane(id, edge) => half(*self.bounds.borrow().get(id)?, *edge),
                Place::All(edge) => half(self.panes_area()?, Some(*edge)),
                // The bar marks these.
                Place::Tab(_) | Place::New => return None,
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
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = t.update(cx, |this, cx| {
                            this.pane_hover(ev.position, cx);
                            this.pane_move(ev.position, ev.pressed_button == Some(MouseButton::Left), window, cx);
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

fn side_of(edge: Edge) -> &'static str {
    match edge { Edge::Left => "left", Edge::Right => "right", Edge::Top => "up", Edge::Bottom => "down" }
}

fn word_of(edge: Edge) -> &'static str {
    match edge { Edge::Left => "left of", Edge::Right => "right of", Edge::Top => "above", Edge::Bottom => "below" }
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
