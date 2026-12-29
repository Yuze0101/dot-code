import { token } from "nsh";

/** Tone design tokens, read reactively so light/dark switches repaint. */
export const ink = () => String(token("tone-ink"));
export const secondary = () => String(token("tone-ink-secondary"));
export const muted = () => String(token("tone-ink-muted"));
export const faint = () => String(token("tone-ink-faint"));
export const bg = () => String(token("tone-bg"));
export const surface = () => String(token("tone-bg-surface"));
export const sidebarBg = () => String(token("tone-bg-sidebar"));
export const subtle = () => String(token("tone-bg-subtle"));
export const recessed = () => String(token("tone-bg-recessed"));
export const border = () => String(token("tone-border"));
export const borderSubtle = () => String(token("tone-border-subtle"));
export const borderStrong = () => String(token("tone-border-strong"));
export const rail = () => String(token("tone-rail"));
export const accent = () => String(token("tone-accent"));
export const accentSolid = () => String(token("tone-accent-solid"));
export const accentInk = () => String(token("tone-accent-ink"));
export const success = () => String(token("tone-success-ink"));
export const danger = () => String(token("tone-danger-ink"));
export const warning = () => String(token("tone-warning-ink"));
export const onPrimary = () => String(token("tone-ink-on-primary"));
