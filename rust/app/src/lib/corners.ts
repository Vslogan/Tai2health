// 设置 › 外观 › 圆角. Every corner in the app is its design radius × one scale: `--corner` on <html>, 1 at the default
// size. Style sheets need nothing for it: vite.config.ts multiplies each px radius they contain. Corners made in code go
// through cornerCss() (inline styles) or corner() (canvas and SVG, which need the number). Circles and pills keep their
// shape: they are written as 50% / var(--radius-full).
import { ref } from "vue";

/** General.CornerSize = radius of a card in px. */
export const CORNER = { min: 0, max: 16, default: 8 };
/** Radii up to 3px sit on things of about 8px (legend squares, thin bars): much more and a square is a circle. */
const SMALL = 3;
const SMALL_MAX = 1.5; // same number as --corner-s in style.css

const scale = ref(1);

/** A radius of `px` in the design, at the size the user picked. Reactive. */
export const corner = (px: number): number => px * (px <= SMALL ? Math.min(scale.value, SMALL_MAX) : scale.value);
/** The same as CSS; `small` for icons, which would lose their own corners. */
export const cornerCss = (px: number, small = px <= SMALL): string => `calc(${px}px * var(${small ? "--corner-s" : "--corner"}))`;

/** Older WebView2 runtimes only draw round corners. */
export const canSquircle = typeof CSS !== "undefined" && CSS.supports("corner-shape", "squircle");

export function applyCorners(g?: { CornerSize: number; IsSquircle: boolean }) {
  const size = Math.min(CORNER.max, Math.max(CORNER.min, g?.CornerSize ?? CORNER.default));
  scale.value = size / CORNER.default;
  const root = document.documentElement;
  if (size === CORNER.default) root.style.removeProperty("--corner");
  else root.style.setProperty("--corner", String(scale.value));
  root.classList.toggle("squircle", !!g?.IsSquircle);
}
