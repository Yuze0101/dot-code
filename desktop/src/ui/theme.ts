import { token } from "nsh";

/** Typed accessors over the active NSH Tone theme tokens. */
export const ink = (): string => String(token("tone-ink"));
export const inkMuted = (): string => String(token("tone-ink-muted"));
export const borderSubtle = (): string => String(token("tone-border-subtle"));
export const panelSurface = (): string => String(token("tone-bg-subtle"));
