// Device pixel grid: 1 real pixel in CSS px, published as `--dpx` (style.css defaults to 1px). At non-integer DPR
// (UiZoom 110% / 125%) Chromium snaps boxes independently so 2px gaps paint as 2 or 3 real pixels. Pixel-critical
// geometry snaps via CSS `round(nearest, <size>, var(--dpx, 1px))` (see Switch.vue).
let last = 0;
let mq: MediaQueryList | undefined;

function publish() {
  const dpr = window.devicePixelRatio || 1;
  if (dpr === last) return;
  last = dpr;
  document.documentElement.style.setProperty("--dpx", `${1 / dpr}px`);
  // a resolution query for the current ratio fires exactly when the ratio changes (the MDN pattern)
  mq?.removeEventListener("change", publish);
  mq = window.matchMedia(`(resolution: ${dpr}dppx)`);
  mq.addEventListener("change", publish);
}

/** Publish `--dpx` before the first paint and keep it in sync with zoom / monitor changes. */
export function initPixelGrid() {
  publish();
  // safety net: page zoom resizes the viewport too
  window.addEventListener("resize", publish);
}
