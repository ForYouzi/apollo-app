// How notifications look. Anything can post one with notify({ title, body,
// level, icon, action }); replace this mod to restyle them all. Click to
// run its action (e.g. go to the agent) and dismiss it.

import { View, div, image } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { machineLabel, props, closeOverlay, openOverlay, run, theme } from "apollo";

const DOT = { error: "blocked", warning: "working", success: "done", info: "accent" };

export default class Toast extends View {
  render(cx) {
    const t = theme();
    const p = props() ?? {};
    const login = /^([a-z0-9][a-z0-9_.-]{0,31}) needs login; run apc machine login \1$/.exec(p.body ?? "");
    const text = (value) => p.fitHeight
      ? div().child(value)
      : div().truncate().child(typeof value === "string" ? value.split("\n", 1)[0] : value);
    return h_flex()
      .id("toast")
      .when(p.fitHeight, (el) => el.w_full().min_h(70).flex_none().py(12))
      .when(!p.fitHeight, (el) => el.size_full())
      .px(18)
      .gap(12)
      .items_center()
      .bg(t.popover)
      .cursor_pointer()
      .hover((s) => s.bg(t.hover))
      .on_click(() => {
        if (p.action?.name) run(p.action.name, p.action.args ?? {});
        closeOverlay(p.overlay);
      })
      .child(p.icon ? image(p.icon).w(18).h(18).flex_none() : div().size(8).rounded(4).flex_none().bg(t[DOT[p.level] ?? "accent"]))
      .child(
        v_flex()
          .flex_1()
          .overflow_hidden()
          .child(text(login ? `${machineLabel(login[1])} needs a login` : p.title ?? "").font_semibold().text_size("normal").text_color(t.foreground))
          .when(!login && Boolean(p.body), (el) => el.child(text(p.body).text_size("small").text_color(t.muted)))
          .when(Boolean(login), (el) => el.child(text("SSH asks you to sign in again.").text_size("small").text_color(t.muted))),
      )
      .when(Boolean(login), (el) => el.child(div().id("toast-login").flex_none().h(24).px(9).flex().items_center().rounded(6)
        .border_1().border_color(t.input).bg(t.raised).text_size("small").font_medium().text_color(t.foreground).cursor_pointer().role("button").hover((s) => s.bg(t.hover))
        .on_click((_e, cx) => {
          cx.stop_propagation();
          openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { login: login[1] } });
          closeOverlay(p.overlay);
        })
        .child("Sign in")),
      );
  }
}
