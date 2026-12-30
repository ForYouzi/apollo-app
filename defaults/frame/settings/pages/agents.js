import { div, svg, image } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { home, knownAgents, run, setShared, shared, spaces } from "apollo";

// Shared with the + menu: the last agents each machine reported.
const KNOWN = "new-menu.agents";
// Agents whose installer was started: the + menu asks afresh until it finds them.
const INSTALLING = "agents.installing";
const off = (person) => Array.isArray(person.hidden_agents) ? person.hidden_agents.filter(key => typeof key === "string") : [];

export const agentsPage = {
  checkAgents(cx) {
    const check = this.agentCheck = (this.agentCheck ?? 0) + 1;
    this.agentList ??= shared(KNOWN)?.[""] ?? [];
    this.agentsFailed = this.agentsChecked = false;
    cx.spawn(async (cx) => {
      let list = null;
      try { list = await knownAgents({ fresh: true }); } catch {}
      if (this.agentCheck !== check) return;
      if (list) {
        this.agentList = list;
        this.agentsChecked = true;
        setShared(KNOWN, { ...shared(KNOWN), "": list });
      } else this.agentsFailed = true;
      cx.notify();
    });
  },

  // settings.json keeps the ones turned off, so an agent installed later is on.
  showAgent(key, on, cx) {
    this.change((p) => {
      const hidden = new Set(off(p));
      on ? hidden.delete(key) : hidden.add(key);
      if (hidden.size) p.hidden_agents = [...hidden].sort();
      else delete p.hidden_agents;
    }, cx, `agent-${key}`);
  },

  // In a tab of its own, so people see it and can answer it. Always on this computer.
  installAgent(agent) {
    const here = spaces().find(s => s.active && !s.machine) ?? spaces().find(s => !s.machine);
    const tab = { folder: home(), argv: agent.install.argv }, name = `Install ${agent.name}`;
    setShared(INSTALLING, [...new Set([...(shared(INSTALLING) ?? []), agent.key])]);
    this.closeWindow();
    if (here) run("tab.new", { ...tab, name, space: here.id });
    else run("space.new", { ...tab, name, machine: "" });
  },

  agents(t) {
    const list = this.agentList ?? [], hidden = new Set(off(this.person));
    const rows = (installed) => list.filter(a => a.installed === installed).map((a) => {
      const on = !hidden.has(a.key);
      // A remembered list may hold another system's commands (Windows and WSL): only a new answer counts.
      const install = !installed && this.agentsChecked ? a.install : null;
      const icon = a.tint ? svg(a.icon).size(15).text_color(t.foreground) : image(a.icon).size(15);
      return this.row(t, h_flex().gap(10).items_center().child(icon.flex_none()).child(div().min_w(0).truncate().child(a.name)),
        install?.command,
        h_flex().gap(12).items_center()
          .when(Boolean(install), el => el.child(this.button(t, `st-install-${a.key}`, "Install", () => this.installAgent(a))))
          .child(this.toggle(t, `st-agent-${a.key}`, on, (_e, cx) => this.showAgent(a.key, !on, cx))), `agent-${a.key}`);
    });
    const here = rows(true), others = rows(false);
    return v_flex().w_full().gap(26)
      .when(this.agentsFailed, el => el.child(h_flex().gap(12).items_center()
        .child(this.notice(t, "Could not check which agents are installed."))
        .child(this.button(t, "st-agents-retry", "Try again", (_e, cx) => { this.checkAgents(cx); cx.notify(); }))))
      .when(!list.length && !this.agentsFailed, el => el.child(div().text_size("normal").text_color(t.muted).child("Checking installed agents…")))
      .when(here.length > 0, el => el.child(this.group(t, "Installed on this computer", here,
        "The + button beside the tabs lists the agents that are on. Turning one off stops nothing that is running.")))
      .when(others.length > 0, el => el.child(this.group(t, "Not installed on this computer", others,
        "Install runs the command shown in a new tab. Agents without a button have no install command Apollo knows.")));
  },
};
