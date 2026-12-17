import { div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { run, updates } from "herdr";
import { MONO } from "../ui.js";

export const updatesPage = {
  stopUpdateCheck() {
    this.updateCheck?.cancel();
    this.updateCheck = null;
    this.asked = null;
  },

  followUpdateCheck(cx) {
    this.updateCheck = cx.timer.after(300, (cx) => {
      if (updates().checking) this.asked = Date.now();
      if (Date.now() - this.asked < 3000) this.followUpdateCheck(cx);
      else this.stopUpdateCheck();
      cx.notify();
    });
  },


  updates(t) {
    const u = updates();
    const a = u.app;
    const c = u.core;
    const checks = !u.off_because && u.checks !== false;
    const at = (secs) => {
      const d = new Date(secs * 1000);
      return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    };
    const asked = this.asked && Date.now() - this.asked < 3000;
    const current = !a.latest && !c.ready;
    const result = u.checking ? null : u.checked
      ? `${current ? `${asked ? "✓ " : ""}Up to date. ` : ""}Checked at ${at(u.checked)}.`
      : u.check_failed
        ? "No successful check. Check your connection and try again."
        : u.mode === "off" ? "Automatic checks are off." : "Checks for updates every hour.";
    const check = u.checking
      ? div().px(12).py(5).text_size(13).text_color(t.dim).child("Checking…")
      : this.button(t, "st-check-updates", "Check now", (_e, cx) => {
          this.stopUpdateCheck();
          this.asked = Date.now();
          run("app.check_updates");
          this.followUpdateCheck(cx);
          cx.notify();
        });
    const app = a.latest
      ? `Apollo ${a.latest} is out. Download it from GitHub Releases.`
      : "Apollo never installs itself. New versions are on the GitHub Releases page.";
    const action = (id, label, callback) =>
      this.button(t, id, label, callback, a.latest ? "secondary" : "primary");
    const core = u.off_because
      ? ["HERDR_APP_NO_UPDATE disables update checks and herdr-core updates.", null]
      : c.managed
        ? [`Managed by ${c.managed}.${c.ready ? ` ${c.ready} is available.` : ""}`, null]
        : c.updating
          ? ["Updating… your terminals keep running.", null]
          : c.error
            ? [`The update failed: ${c.error}`, action("st-core-retry", "Try again", () => run("app.update_core"))]
            : c.ready
              ? [`${c.ready} is available. Your terminals keep running through the update.`, action("st-core-update", "Update herdr-core", () => run("app.update_core"))]
              : checks
                ? [null, null]
                : ["This build does not check for new core releases.", null];

    const version = (label, value) => h_flex().items_center().gap(6).child(label)
      .when(Boolean(value), el => el.child(div().font_family(MONO).text_size(12).text_color(t.dim).child(value)));
    // The shared auto setting also means notify-only in Apollo.
    const mode = u.mode === "off" ? "off" : "notify";
    return v_flex().w_full().gap(20)
      .when(checks, (el) => el.child(this.group(t, "Update mode", [
        this.row(t, "Apollo and herdr-core", mode === "off" ? "Checks only when you choose Check now." : "Checks hourly and notifies you of new releases.",
          this.segmented(t, "st-updates", [["notify", "Notify only"], ["off", "Off"]], mode,
            (value, cx) => this.change(p => { p.updates = value; }, cx, "updates")), "updates"),
        this.row(t, "Check for updates", result, check),
      ])))
      .child(this.group(t, "Apollo", [
        this.row(t, version("Apollo", a.version), app, h_flex().max_w_full().flex_wrap().gap(8)
          .child(this.button(t, "st-whats-new", "What's new", () => run("app.whats_new")))
          .child(this.button(t, "st-app-update", a.latest ? "Download" : "GitHub Releases", () => run("app.update"), a.latest ? "primary" : "secondary"))),
      ]))
      .child(this.group(t, "herdr-core", [
        this.row(t, version("herdr-core", c.version), core[0], core[1]),
      ]));
  },
};
