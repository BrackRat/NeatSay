export type HeroThemeChoice = "dark" | "light";

export const SLANT_HALF = 7;

export const SPLIT_POSITIONS = {
  FULL_LIGHT: -0.12,
  PEEK_DARK: 0.02,
  HOVER_LIGHT: 0.37,
  CENTER: 0.5,
  HOVER_DARK: 0.63,
  PEEK_LIGHT: 0.98,
  FULL_DARK: 1.12,
} as const;

export interface DiagonalGeometry {
  topPct: number;
  bottomPct: number;
  clipPath: string;
  svgX1: number;
  svgX2: number;
  bladeVisibility: number;
}

function clamp01(value: number): number {
  return Math.max(0, Math.min(1, value));
}

/**
 * Computes CSS polygon clip-path and SVG diagonal seam coordinates for a split progress.
 * `progress = 0.5` centers a ~10-12° diagonal cut; `<= FULL_LIGHT` hides dark completely;
 * `>= FULL_DARK` reveals dark across 100% of the viewport.
 */
export function computeDiagonalGeometry(progress: number): DiagonalGeometry {
  const topPct = progress * 100 + SLANT_HALF;
  const bottomPct = progress * 100 - SLANT_HALF;

  // Completely off-screen when top edge is <= 0% (full light) or bottom edge is >= 100% (full dark).
  let bladeVisibility = 0;
  if (topPct > 0 && bottomPct < 100) {
    const leftMargin = clamp01(topPct / 8);
    const rightMargin = clamp01((100 - bottomPct) / 8);
    bladeVisibility = Math.min(leftMargin, rightMargin);
  }

  return {
    topPct,
    bottomPct,
    clipPath: `polygon(0% 0%, ${topPct.toFixed(3)}% 0%, ${bottomPct.toFixed(3)}% 100%, 0% 100%)`,
    svgX1: topPct * 10,
    svgX2: bottomPct * 10,
    bladeVisibility,
  };
}

/**
 * Maps current selection and hover state to the target split progress.
 */
export function targetSplitPosition(
  selected: HeroThemeChoice | null,
  hovered: HeroThemeChoice | null
): number {
  if (selected === null) {
    if (hovered === "dark") return SPLIT_POSITIONS.HOVER_DARK;
    if (hovered === "light") return SPLIT_POSITIONS.HOVER_LIGHT;
    return SPLIT_POSITIONS.CENTER;
  }
  if (selected === "dark") {
    return hovered === "light" ? SPLIT_POSITIONS.PEEK_LIGHT : SPLIT_POSITIONS.FULL_DARK;
  }
  return hovered === "dark" ? SPLIT_POSITIONS.PEEK_DARK : SPLIT_POSITIONS.FULL_LIGHT;
}
