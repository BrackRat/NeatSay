/**
 * Hover state of the capsule's style picker. After a pick the row collapses
 * back under a pointer that hasn't moved; without `suppressed` that counts as
 * a fresh hover and the row would flick open again.
 */
export interface PickerState {
  open: boolean;
  suppressed: boolean;
}

export type PickerEvent = "enter" | "leave" | "pick";

export const CLOSED_PICKER: PickerState = { open: false, suppressed: false };

export function pickerReducer(state: PickerState, event: PickerEvent): PickerState {
  switch (event) {
    case "enter":
      return state.suppressed ? state : { open: true, suppressed: false };
    case "leave":
      return CLOSED_PICKER;
    case "pick":
      return { open: false, suppressed: true };
  }
}

/** Close a moment after the pointer leaves, so width changes can't flap it. */
export const PICKER_CLOSE_DELAY_MS = 180;
