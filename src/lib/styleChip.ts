/**
 * Wording of the done capsule's offer: 以后在 [icon] 中都用「精炼要点」.
 * The icon stands for the app; its name is used only when there is no icon.
 */
export function offerText(
  styleName: string,
  appName: string,
  hasIcon: boolean
): { before: string; appName: string | null; after: string } {
  return {
    before: "以后在",
    appName: hasIcon ? null : appName,
    after: `中都用「${styleName}」`,
  };
}

/** Shown once the offer is accepted. */
export const REMEMBERED_TEXT = "记住了";

/** The "1–4 切换风格" hint shows for the first three dictations with digit keys on. */
export function shouldShowDigitHint(count: number, enabled: boolean): boolean {
  return enabled && count < 3;
}

export const DIGIT_HINT_KEY = "ns.styleHintCount";

export const WHEEL_HINT_LIMIT = 3;

/** Show the subtle wheel hint in the expanded picker until used once or seen 3 hover-picks. */
export function shouldShowWheelHint(count: number, quickCount: number): boolean {
  return quickCount >= 2 && count < WHEEL_HINT_LIMIT;
}
