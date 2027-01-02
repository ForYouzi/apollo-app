import { View, div, svg, image } from "gpui-kit";
import { h_flex } from "gpui-base";
import { agents, machineLabel, machines, panes, props, run, spaces, theme, home } from "apollo";

function icon(p, size, color) {
  if (!p?.icon) return null;
  return p.tint ? svg(p.icon).size(size).flex_none().text_color(color) : image(p.icon).w(size).h(size).flex_none();
}

function folder(cwd) {
  if (!cwd) return "";
  const h = home();
  return cwd === h ? "~" : cwd.startsWith(h + "/") ? "~" + cwd.slice(h.length) : cwd;
}

function programInk(theme, background) {
  const rgb = [1, 3, 5].map(i => parseInt(background.slice(i, i + 2), 16));
  const linear = channel => {
    const srgb = channel / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  };
  const light = 0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2]);
  const black = (light + 0.05) / 0.05;
  const white = 1.05 / (light + 0.05);
  const ink = black >= white ? 0 : 255;
  const mix = weight => "#" + rgb.map(channel =>
    Math.round(channel + (ink - channel) * weight).toString(16).padStart(2, "0")
  ).join("");
  const foreground = mix(1);
  return {
    ...theme, foreground, muted: foreground, dim: mix(0.78), hover: mix(0.12),
    accent: foreground, working: foreground, blocked: foreground, done: foreground,
  };
}

export default class Pane extends View {
  init() { this.hovered = false; }

  button(t, id, icon, command, args) {
    return div()
      .id(id)
      .p(3)
      .rounded(4)
      .text_color(t.dim)
      .hover((s) => s.bg(t.hover).text_color(t.foreground))
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation()) // Else the header would be dragged by it.
      .on_click((_e, cx) => {
        cx.stop_propagation();
        run(command, args);
      })
      .child(svg(`mods/pane/${icon}.svg`).size(14));
  }

  render() {
    const pane = props()?.pane;
    const all = panes();
    const p = all.find(p => p.pane === pane);
    if (!p) return div();
    const base = theme();
    const background = p.program_background;
    const t = background ? programInk(base, background) : base;
    const name = p.names?.short ?? p.name ?? p.default_name; // One with a mod has no terminal.
    // It shows an agent that another one started and that has no pane of its own.
    const child = Boolean(p.agent_terminal) && p.agent_terminal !== p.terminal && agents().some(a => a.address === p.agent_terminal && Boolean(a.starter));
    // What the header says fades with the pane. What its agent needs doesn't.
    const rest = 1 - (p.veil ?? 0);
    const pic = icon(p.program, 14, t.foreground);
    // What it shows now is on another machine: which one, and the space. Red while it is away.
    const on = id => id?.includes("/") ? id.split("/")[0] : null, isAway = name => Boolean(name) && machines().some(m => m.name === name && !m.connected);
    const machine = on(p.shown ?? p.terminal), away = isAway(machine);
    const st = away || isAway(on(p.terminal)) ? null : p.status; // Away, nothing says how it is now. The status is that of its own terminal.
    const place = machine && spaces().find(s => s.tabs?.some(tab => tab.id === p.tab))?.name;
    const step = () => div().flex_none().opacity(rest).text_color(t.dim).child("›");
    return h_flex()
      .id(`pane-head-${pane}`)
      .size_full()
      .px(14)
      .gap(8)
      .items_center()
      .when(!background, el => el.bg(t.background))
      .text_size("normal")
      .on_hover((hovered, cx) => { this.hovered = hovered; cx.notify(); })
      // With the agent that is shown: the first click of a double-click keeps a child of its agent there.
      .on_click(() => run("pane.focus", { pane, ...(p.agent_terminal && { terminal: p.agent_terminal }) }))
      .on_mouse_down("left", (e, cx) => { if (e.click_count !== 2) return; cx.stop_propagation(); p.agent_terminal ? run("agent.rename", { terminal: p.agent_terminal }) : run("pane.rename", { pane }); })
      .when(Boolean(machine), el => el.child(h_flex().id(`ph-machine-${pane}`).flex_none().max_w(180).min_w(0).gap(6).items_center().opacity(away ? 1 : rest)
        .text_color(away ? t.blocked : t.muted).tooltip(away ? `${machineLabel(machine)} is away` : `Runs on ${machineLabel(machine)}`)
        .child(svg("mods/workspace-chrome/server.svg").size(12).flex_none()).child(div().min_w(0).truncate().child(machineLabel(machine)))).child(step())
        .when(Boolean(place), el => el.child(div().flex_none().max_w(140).truncate().opacity(rest).text_color(t.muted).child(place)).child(step())))
      .when(child, el => el.child(svg("mods/workspace-chrome/corner-down-right.svg").size(12).flex_none().opacity(rest).text_color(t.dim)))
      .when(Boolean(pic), (el) => el.child(div().flex_none().opacity(rest).child(pic)))
      .child(div().flex_none().truncate().max_w(260).font_medium().opacity(rest).text_color(t.foreground).child(name))
      .when(p.zoomed, el => el.child(h_flex().id(`ph-zoomed-${pane}`).flex_none().h(20).px(7).gap(5).items_center().rounded(6)
        .bg(t.accent + "24").text_size("small").font_medium().text_color(t.accent).cursor_pointer()
        .hover(s => s.bg(t.accent + "38")).tooltip("Show all panes")
        .on_click((_e, cx) => { cx.stop_propagation(); run("pane.zoom", { pane }); })
        .child(svg("mods/pane/unzoom.svg").size(12))
        .child(`Zoomed · ${all.filter(o => o.tab === p.tab).length} panes`)))
      .child(div().flex_1().truncate().opacity(rest).text_color(t.dim).child(p.branch ? `${folder(p.cwd)} · ${p.branch}` : folder(p.cwd)))
      .when(st === "working", el => el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)))
      .when(st === "blocked", el => el.child(div().flex_none().px(6).h(18).flex().items_center().rounded(5).bg(t.blocked + "26").text_size("small").font_semibold().text_color(t.blocked).child("Needs you")))
      .when(st === "done", el => el.child(div().size(7).flex_none().rounded(4).bg(t.done)))
      .when(this.hovered, el => el
        .child(this.button(t, `ph-r-${pane}`, "split-right", "pane.split", { direction: "right", pane }))
        .child(this.button(t, `ph-d-${pane}`, "split-down", "pane.split", { direction: "down", pane }))
        .child(this.button(t, `ph-z-${pane}`, p.zoomed ? "unzoom" : "zoom", "pane.zoom", { pane }))
        .child(this.button(t, `ph-x-${pane}`, "close", "pane.close", { pane })));
  }
}
