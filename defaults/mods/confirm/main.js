// Asks before something destructive, e.g. "Close space?". Opened as a
// dialog with props { title, detail, command: { name, args } }. With `groups` ([{ title, tone, programs }], by
// address) it names what happens to each program instead of `detail`, `most` of each group; `starts`: so many more
// are only just starting, and end with the first ones. `changed`: it was asked before, and something else is there by now.
// The button says what the title asks. Enter confirms (runs the command), Esc cancels.

import { View, div, image, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { agents, run, props, closeOverlay, machineLabel, machines, terminals, theme } from "apollo";

export default class Confirm extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.handle.focus();
  }

  yes() {
    const p = props();
    closeOverlay(p.overlay);
    run(p.command.name, p.command.args ?? {});
  }

  // What a close does to each program: its name, how it is going and where it runs.
  programs(t, { groups, most, starts }) {
    const known = new Map([...terminals().map((one) => [one.address, one]), ...agents().map((one) => [one.address, one])]);
    const words = { blocked: "Needs you", working: "Working", done: "Done", idle: "Idle" };
    // What was known of it when its machine went away.
    const was = { blocked: "Needed you", working: "Was working", done: "Was done", idle: "Was idle" };
    const away = (m) => Boolean(m) && machines().some((k) => k.name === m && !k.connected);
    const line = () => h_flex().h(26).gap(10).items_center().flex_none();
    const row = (address) => {
      const one = known.get(address), machine = address.includes("/") ? address.split("/")[0] : null, icon = one?.program?.icon;
      return line().child(div().size(15).flex_none().when(Boolean(icon), (el) => el.child(one.program.tint ? svg(icon).size(15).text_color(t.foreground) : image(icon).size(15))))
        .child(div().flex_1().min_w(0).truncate().text_color(t.foreground).child(one?.names?.short ?? address))
        .when(Boolean(words[one?.status]), (el) => el.child(div().flex_none().text_size("small").text_color(one.status === "idle" || away(machine) ? t.dim : t[one.status]).child((away(machine) ? was : words)[one.status])))
        .child(h_flex().w(130).flex_none().gap(5).items_center().text_size("small").text_color(t.muted)
          .child(svg(`mods/workspace-chrome/${machine ? "server" : "monitor"}.svg`).size(12).flex_none()).child(div().min_w(0).truncate().child(machine ? machineLabel(machine) : "This computer")));
    };
    const rest = (text) => line().pl(25).text_size("small").text_color(t.dim).child(text);
    return groups.map((group, i) => v_flex().flex_none().pb(12).child(div().h(24).text_color(t[group.tone] ?? t.foreground).font_medium().child(group.title))
      .children(group.programs.slice(0, most).map(row))
      .when(group.programs.length > most, (el) => el.child(rest(`and ${group.programs.length - most} more`)))
      .when(i === 0 && starts > 0, (el) => el.child(rest(`${group.programs.length ? "and " : ""}${starts} that ${starts === 1 ? "is" : "are"} only just starting`))));
  }

  render(cx) {
    const t = theme();
    const p = props() ?? {};
    const button = (id, label, bg, fg, onClick) =>
      h_flex().id(id).h(32).px(14).min_w(0).items_center().rounded(8).border_1().border_color(id === "no" ? t.input : bg).bg(bg).text_color(fg).cursor_pointer().hover((s) => s.opacity(0.88)).on_click(onClick).child(div().min_w(0).truncate().child(label));
    return v_flex()
      .id("confirm")
      .track_focus(this.handle)
      .on_key_down((e, cx) => {
        if (e.key === "enter") this.yes();
        else if (e.key === "escape") closeOverlay(props().overlay);
        else return;
        cx.stop_propagation();
      })
      .size_full()
      .min_h(0)
      .p(18)
      .gap(12)
      .rounded(8)
      .bg(t.popover)
      .text_size("normal")
      .child(h_flex().items_center().child(div().flex_1().text_size("big").font_semibold().text_color(t.foreground).child(p.title ?? "Are you sure?")).child(div().text_size("small").text_color(t.dim).child("Esc")))
      .when(Boolean(p.changed), (el) => el.child(div().flex_none().font_medium().text_color(t.working).child("Something changed meanwhile. Please look again.")))
      .child(p.groups?.length ? v_flex().flex_1().min_h(0).overflow_y_scrollbar().children(this.programs(t, p)) : div().flex_1().min_h(0).overflow_y_scrollbar().text_color(t.muted).child(p.detail ?? ""))
      .child(
        h_flex()
          .justify_end()
          .gap(8)
          .text_size("small")
          .child(button("no", "Cancel", t.raised, t.foreground, () => closeOverlay(props().overlay)))
          .child(button("yes", p.title?.endsWith("?") ? p.title.slice(0, -1) : "Confirm", t.solid, t.solid_foreground, () => this.yes())),
      );
  }
}
