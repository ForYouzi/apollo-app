import { layout, layoutOptions, run, setShared, shared } from "herdr";

export const SIDEBAR = { id: "sidebar" };
export const DEFAULT_SIDEBAR_WIDTH = 268;
// Narrower, rows have room for a name and little else.
export const roomy = width => typeof width === "number" && width >= 190;
export const sidebarMode = () => layoutOptions().sidebar_button === "hide" ? "hide" : "rail";
// Folded, the sidebar keeps its width and shows only names and who is at work. Only the button folds it.
const foldKey = () => JSON.stringify(["sidebar.folded", shared("layout")]);
export const isFolded = () => shared(foldKey()) === true;
export const setFolded = yes => { if (isFolded() !== yes) setShared(foldKey(), yes || null); };
// A hidden sidebar leaves the sheet at the window's edge, so a margin takes its place.
// Both changes go out together: one resize for the terminals, not two.
const MARGIN = { id: "sheet-left-margin" };
export const hideSidebar = () => { run("layout.hide", SIDEBAR); run("layout.show", MARGIN); };
export const showSidebar = () => { run("layout.show", SIDEBAR); run("layout.hide", MARGIN); };

// Earlier versions folded to 44 or 76 pixels of icons, and kept the width from before.
export function widenOldRail(sidebar) {
  if (![44, 76].includes(sidebar?.size?.px)) return;
  setFolded(true);
  const before = [JSON.stringify(["sidebar.width", shared("layout")]), "sidebar.width"].map(key => shared(key)).find(roomy);
  run("layout.resize", { ...SIDEBAR, px: before ?? DEFAULT_SIDEBAR_WIDTH });
}

export function findNode(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) {
    const found = findNode(child, id);
    if (found) return found;
  }
  return null;
}

// macOS draws its window buttons over the sidebar's top, as large at every zoom. Without room for
// the sidebar button beside them, the tab row has it.
export const buttonFits = (root, width, window, zoom) => window?.platform !== "macos" || window.titlebar === "system" || Boolean(window.fullscreen)
  || (width - 34) * zoom >= (root?.traffic_lights?.[0] ?? 12) + 64;
export const buttonLabel = hidden => hidden ? "Show sidebar" : isFolded() ? "Unfold sidebar" : sidebarMode() === "hide" ? "Hide sidebar" : "Fold sidebar";

export function toggleSidebar() {
  const sidebar = findNode(layout(), SIDEBAR.id);
  if (!sidebar) return;
  if (sidebar.hidden) showSidebar();
  else if (isFolded()) setFolded(false);
  else if (sidebarMode() === "hide") hideSidebar();
  else setFolded(true);
}
