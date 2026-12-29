import { telemetry } from "apollo";

export const privacyPage = {
  privacy(t) {
    const reason = telemetry()?.off_because;
    const why = reason && reason !== "APOLLO"
      ? `Off for now: ${reason} is set where Apollo started.`
      : "Off: Apollo collects no usage data.";
    return this.group(t, "Usage data", [
      this.row(t, "Anonymous usage data", why),
      this.row(t, "What we send", "Apollo never sends usage data."),
    ]);
  },
};
