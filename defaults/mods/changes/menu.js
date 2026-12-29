// The right-click menu: a popup of this same mod. The page keeps what each item does; the popup only
// says which one was picked, so it never acts on a page that is gone.
import { View, div } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { closeOverlay, openOverlay, props, run, theme } from "apollo";

// The last few menus by number, so that a popup never picks from one opened after it.
const shared = globalThis[Symbol.for("apollo.changes.menus")] ??= { last: 0, menus: new Map() };
const ROW = 29, RULE = 9;

// `items`: { label, hint?, act(cx) } or "-".
export function openMenu(items) {
  const id = ++shared.last;
  shared.menus.set(id, items); shared.menus.delete(id - 5);
  openOverlay({ mod: "changes", kind: "popup", width: 270, height: 10 + items.reduce((h, i) => h + (i === "-" ? RULE : ROW), 0), props: { menu: items.map((i) => i.label ?? i), id } });
}

// `picked`: "menu-item".
export function pickMenu(picked, cx) {
  const [id, at] = picked.split("-").map(Number), item = shared.menus.get(id)?.[at];
  shared.menus.delete(id);
  item?.act?.(cx);
}

export function menuInit(view, cx) {
  view.items = shared.menus.get(props()?.id) ?? []; view.at = view.items.findIndex((i) => i !== "-");
  view.handle = cx.focus_handle(); view.handle.focus();
}

export function menuRender(view) {
  const t = theme(), { items } = view, close = () => closeOverlay(props()?.overlay);
  const pick = (i) => { close(); run(`changes.pick-${props()?.id}-${i}`); };
  const step = (by) => { do view.at = (view.at + by + items.length) % items.length; while (items[view.at] === "-"); };
  return v_flex().id("changes-menu").track_focus(view.handle).w_full().min_h(0).p(5).bg(t.popover).text_size("normal").text_color(t.foreground)
    .on_key_down((e, cx) => {
      if (e.key === "down") step(1); else if (e.key === "up") step(-1);
      else if (e.key === "enter") pick(view.at); else if (e.key === "escape") close(); else return;
      cx.stop_propagation(); cx.notify();
    })
    .children(items.map((item, i) => item === "-" ? div().h(1).mx(7).my(4).bg(t.border)
      : h_flex().id(`menu-${i}`).h(ROW).px(9).gap(10).rounded(7).items_center().cursor_pointer().when(i === view.at, (el) => el.bg(t.selected)).hover((s) => s.bg(t.hover)).on_click(() => pick(i))
        .child(div().flex_1().min_w(0).truncate().child(item.label)).when(Boolean(item.hint), (el) => el.child(div().flex_none().text_size("small").text_color(t.muted).child(item.hint)))));
}
