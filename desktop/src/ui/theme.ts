import { token } from "nsh";

/** Typed accessors over the active NSH Tone theme tokens. */
export const ink = (): string => String(token("tone-ink"));
export const inkSecondary = (): string => String(token("tone-ink-secondary"));
export const inkMuted = (): string => String(token("tone-ink-muted"));
export const inkFaint = (): string => String(token("tone-ink-faint"));
export const borderSubtle = (): string => String(token("tone-border-subtle"));
export const border = (): string => String(token("tone-border"));
export const panelSurface = (): string => String(token("tone-bg-subtle"));
export const raisedSurface = (): string => String(token("tone-bg-surface"));
export const recessedSurface = (): string => String(token("tone-bg-recessed"));
export const bubbleSurface = (): string => String(token("tone-bg-bubble"));
export const accent = (): string => String(token("tone-accent"));
export const successInk = (): string => String(token("tone-success"));
export const dangerInk = (): string => String(token("tone-danger"));
