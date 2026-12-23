# Dot Code UI style contract

Every surface under `crates/ui` follows these rules. `crates/ui/ext/dot-code-native/tests/design_system.rs`
enforces them, and the tokens live in `nsh.json` under `"tailwind"`.

## Type

| Token | Size | Role |
|---|---|---|
| `text-meta` | 11 | Labels, metadata, shortcuts; the floor |
| `text-body` | 13 | Component body copy |
| `text-title` | 15 | Small display readouts |
| `text-heading` | 18 | Section and dialog headings |
| `text-display` | 24 | Large display headings |
| `text-hero` | 32 | Welcome and empty-state heroes |

- Every `Text` declares `font-mono` and one of the six type tokens. `font-display`
  (Doto) is only allowed with
  `text-title` or larger, never on body copy, buttons or menus.
- Tracking is `tracking-tight` for display headings, `tracking-label` (0.12em)
  or `tracking-caps` (0.18em) for short capitals.
- Leading uses only `none`, `tight`, `snug`, `normal`, `relaxed` or `loose`;
  `leading-relaxed` belongs only to `text-body` prose.
- No arbitrary `text-[...]` or standard Tailwind `text-xs`/`text-sm`/... steps.

## Space and size

- The layout grid is 4 points. Padding, margin, gap and offsets use only
  steps `0, 1, 2, 3, 4, 6, 8` (0, 4, 8, 12, 16, 24, 32 points). Half steps and
  `5`/`7` are rejected.
- Dimensions use integer 4-point steps (`w-95`, `max-h-90`) or named
  containers: `menu` 220, `compact` 420, `reading` 560, `panel` 680,
  `dialog` 620, `dialog-wide` 760, `content` 880, `settings` 1120,
  `viewer` 1200.
- Percentage caps use fractions (`18/25` = 72%, `9/20` = 45%, `2/5` = 40%).
- The 2-point pixel unit may use `0.5` (`h-0.5`, `size-0.5`); 1-point rules use
  `h-px`. No arbitrary
  `w-[...]`, `max-w-[...]` or other bracket values.

## Surface, color and motion

- Square corners only. Radius tokens are zero and `rounded-*` is rejected.
- Flat surfaces only: no `shadow-*`, and no `transition-*`, `duration-*`,
  `animate-*` or `ease-*`. State changes are hard cuts.
- Colors are semantic tokens only (`background`, `card`, `secondary`, `muted`,
  `popover`, `accent`, `primary`, `destructive`, `foreground`,
  `muted-foreground`, `border`, `input`, `ring`, `sidebar-*`). No palette
  colors or literal values. Modal dialogs, sheets and drawers use
  `bg-background text-foreground`; floating menus, popovers and tooltips use
  `bg-popover text-popover-foreground`.
- `primary` is a line, fill or signal. Readable orange text uses
  `text-accent-foreground`; text on a primary fill uses
  `text-primary-foreground`. `text-primary` as page text is rejected, and
  focus rings use `ring-ring`, never `ring-primary`.
- Borders are 1-point hairlines. A 2-point rule is allowed only on a single
  edge (`border-l-2`, `border-b-2`, ...) for active or signal state; no
  `border-2` or wider.
