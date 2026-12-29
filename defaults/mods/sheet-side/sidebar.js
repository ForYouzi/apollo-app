import { layout, layoutOptions, run, setShared, shared } from "apollo";

export const SIDEBAR = { id: "sidebar" };
export const DEFAULT_SIDEBAR_WIDTH = 268;
// Folded, the sidebar is this wide (the layout's `fold`) and shows icons. Only the button folds it: a drag
// stops at the narrowest open width (its `min`), and pulling the folded one wider opens it.
const FOLDED_WIDTH = 56, NARROWEST = 120;
const unfolded = width => typeof width === "number" && width >= NARROWEST;
export const sidebarMode = () => layoutOptions().sidebar_button === "hide" ? "hide" : "rail";
const node = () => findNode(layout(), SIDEBAR.id);
export const isFolded = () => (node()?.size?.px ?? DEFAULT_SIDEBAR_WIDTH) <= FOLDED_WIDTH;
const widthKey = () => JSON.stringify(["sidebar.width", shared("layout")]);
const resize = px => run("layout.resize", { ...SIDEBAR, px });
// What unfolding brings back.
export const rememberWidth = width => { if (unfolded(width) && shared(widthKey()) !== width) setShared(widthKey(), width); };
export function fold() {
  rememberWidth(node()?.size?.px);
  resize(FOLDED_WIDTH);
}
export const unfold = () => resize([widthKey(), "sidebar.width"].map(key => shared(key)).find(unfolded) ?? DEFAULT_SIDEBAR_WIDTH);
// A hidden sidebar leaves the sheet at the window's edge, so a margin takes its place.
// Both changes go out together: one resize for the terminals, not two.
const MARGIN = { id: "sheet-left-margin" };
export const hideSidebar = () => { run("layout.hide", SIDEBAR); run("layout.show", MARGIN); };
export const showSidebar = () => { run("layout.show", SIDEBAR); run("layout.hide", MARGIN); };

// A width saved by an earlier version can be too wide for icons and too narrow for the rest. Gives the one to go to.
export const snapped = width => width > FOLDED_WIDTH && width < NARROWEST ? NARROWEST : null;
export const resizeSidebar = resize;

// Earlier versions folded to 44 or 76 pixels, or kept the width and only remembered the fold.
export function adoptOldFold(sidebar) {
  const old = JSON.stringify(["sidebar.folded", shared("layout")]);
  if (shared(old) === true) {
    setShared(old, null);
    if (!isFolded()) fold();
  } else if ([44, 76].includes(sidebar?.size?.px)) resize(FOLDED_WIDTH);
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
  else if (isFolded()) unfold();
  else if (sidebarMode() === "hide") hideSidebar();
  else fold();
}
