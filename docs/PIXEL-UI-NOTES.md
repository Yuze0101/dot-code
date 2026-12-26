# Pixel UI notes — what Skecher UI does in `git-merge-flow` / `migration-ledger`

Source studied: `CoDesign-Spa27/skecher-ui` (`components/ui-components/git-merge-flow.tsx` 1069
lines, `migration-ledger.tsx` 1370 lines). Both are **shadcn registry components** (source is
copied, not imported), `"use client"`, React + Motion (`motion/react`) + one canvas. They are the
same visual language: a **pixel-grid instrument panel** — 3px-pitch dithered dot field inside a
double-bezel card, with crisp HTML text/mono labels overlaid on top.

This file records the transferable technique, not the components. Use it when we want this look
in our Ratatui TUI (all numbers are for a 3px canvas pitch; a terminal equivalent is a 1-cell
pitch with half-block/braille/shade glyphs).

## 1. Three-layer composition

1. **Chrome (HTML/Tailwind):** outer card `rounded-[22px] border bg-muted/50 p-1.5` + 3-layer
   shadow, inner `rounded-[16px] border bg-background` + inner-highlight inset shadow.
2. **Scene (canvas):** absolutely positioned inside a fixed-height wrapper
   (`minHeight = MAIN_Y + LANE_GAP*lanes + 30` in merge; `SCENE_H = 156` in ledger). Only the
   *pixel field, rails, fills, glows* are drawn here — never text.
3. **Crisp overlay (HTML/SVG/motion):** branch names, SHAs, cylinder outlines, captions,
   percent read-out, status glyphs. They sit above the canvas and use Motion for transitions
   (blur/opacity), so small text never blurs through canvas scaling.

Consequence: the canvas only carries soft, alias-tolerant marks (dots, halos, dither); every sharp
edge is DOM/SVG. This is why it reads as "designed" instead of "canvas app".

## 2. The pixel grid primitives

Shared constants in all three Skecher pixel scenes (`deployment-process`, `migration-ledger`,
`git-merge-flow`):

```ts
const PITCH = 3;    // grid step in CSS px
const CELL  = 2;    // drawn square inside the pitch -> 1px dark gutter = LED/marquee look
```

Drawing a pixel is always **snapped to the grid**:
`ctx.fillRect(Math.round(x / PITCH) * PITCH, Math.round(y / PITCH) * PITCH, CELL, CELL)`.
The 1px gutter between 2px cells is the entire aesthetic: it prevents subpixel shimmer and gives
the dot-matrix feel even when cells merge into solid areas.

Helper repertoire (ledger, richer than merge):

- `put(grid, c, r, alpha, lit)` — integer-cell write into two parallel buffers:
  `alpha: Float32Array`, `lit: Uint8Array` (lit = accent color, dim = neutral foreground).
  Overwrite rule: `a > alpha[i] || (lit && !lit[i] && a > alpha[i]*0.6)` — lit always wins ties.
- `splat(grid, x, y, a, lit)` — bilinear splat into 4 neighboring cells with weight
  `(1-wx)(1-wy)*1.6`. This is what makes curves and flowing text anti-aliased *in grid space*
  without anti-aliasing per pixel.
- `dot(x, y, alpha)` (merge) — snap + fill, used when shapes are already exact curves.
- `blob(x, y, radius, alpha)` — round disc of grid dots, rim at 0.7 alpha.
- `ring(x, y, radius, alpha)` — dots placed along a circumference at step `PITCH*1.4`, used for
  shockwave rings on commit/merge/event; radius grows with age and alpha decays `(1 - age/t)`.
- `drawGrid(ctx, grid, litColor, dimColor)`: **quantize then batch**. Alpha goes into
  `LEVELS = 12` buckets × 2 (lit/dim) = 24 buckets; each bucket is one `fillStyle + globalAlpha`
  and one `beginPath()/rect().../fill()` call. This is the main perf trick: thousands of pixels,
  24 draw calls.

## 3. Dither everywhere (the "pixel atmosphere")

4×4 Bayer matrix, values pre-normalized to `(v + 0.5) / 16`:
`[0,8,2,10, 12,4,14,6, 3,11,1,9, 15,7,13,5]`.

Used for:
- **Shadow** under the cylinders: ellipse in grid space, skip cell when
  `BAYER[(r%4)*4 + (c%4)] > (1-d)*0.8`, alpha `0.22*(1-d)`.
- **Liquid inside cylinders**: below the surface, density from flow sine + depth + wall
  darkening, then `on = smooth(threshold-0.12, threshold+0.12, density)`; alpha
  `0.12 + on*0.62 + meniscus + floorGlow`.
- **Ambient texture**: sparse static dust — `hash(c, r, seed) > 0.955` precomputed once per
  resize into `grid.texture`, drawn at alpha 0.05 (merge uses `> 0.988`).
- **CSS dither bars** (`DitherBar`, and `QueueBar` in merge): pure CSS dot pattern
  `radial-gradient(circle, currentColor 0.9px, transparent 1.1px) 0 50% / 5px 5px repeat-x`,
  and for the bar each of 34 columns has two 2px cells whose inner alpha is
  `BAYER[(index%4)*4 + ((index>>2)%4)]`-modulated (`texture = pattern > 0.35 ? 0.85 : 0.4`),
  over a dim track at opacity 0.12. No canvas needed for small widgets.

## 4. Motion model: one scalar drives everything

Both components use **a single MotionValue per scenario** and derive every visual from it —
this is the core architectural lesson.

- `git-merge-flow`: `progress: 0..count` (one unit per branch lane), plus `tangle: 0..1`.
  Per-lane head is `clamp(progress - index, 0, 1)`; a lane's phase is *derived*, never stored:
  `head >= 0.999 => merged`, `0 < head < 1 => merging`, else queued. `tangle` is nonzero only for
  the conflict lane.
- `migration-ledger`: `progress: 0..1` per running migration, reset per job; the *direction*
  (`up`/`down`) flips the meaning: rollback reads `1 - value` (rail fill, row count, cylinder
  levels). One value, two directions, no duplicated animations.

Drive it with `animate(value, to, { duration, ease })` from Motion (not CSS/WAAPI) so the same
value feeds both React overlay (`useTransform`/`useMotionValueEvent` -> state for the DOM) and
the rAF canvas loop (`progress.get()`) with no re-render per frame. React state changes are
only on *threshold crossings*: `setActive(Math.min(count, Math.floor(value + 1e-4)))`,
`setMerged(Math.floor(value + 1e-4))`, `setPhase(...)`. So React renders maybe 5 times for a
10-second animation.

Sequencing is done by awaiting the same animation handles (merge):

```ts
while (progress.get() < goal) {
  const zip = animate(progress, to, { duration: (0.9 + commits*0.42) * span, ease: zipEase });
  controls.push(zip); await zip;
  if (to < goal) await sleep(BRANCH_PAUSE * 1000);  // 0.28s
}
```

Duration scales with content (commits per branch), so the choreography feels data-driven, not
fixed. The ledger does the same via `migration.duration ?? 1600` ms per migration + `GAP_MS 520`
between jobs.

**Shared time-share inside one progress** — ledger splits 0..1 into phases by constant:
`TYPE_SHARE = 0.42` (SQL types out over the first 42%, `ceil(value/TYPE_SHARE * len)`),
`FAIL_POINT = 0.64` (a failing migration only animates to 64% then throws away the progress),
row count reads the whole range `value * rows` (or `(1-value) * rows` on rollback).
Pick sub-windows with named constants, not with extra animation values.

## 5. Geometry is precomputed, never computed per frame

Merge builds a `Geometry` object once per resize (`sceneGeometry(width, sizes, behind)`):

- cubic bezier sampled to 120 points for fork curves and merge curves;
- `resample(dense, spacing)` walks arc length and emits points only every `RAIL_GAP = 6` px,
  carrying **unit normal (`nx, ny`) and normalized arc position `s = travelled/length`**.
  The normals are what allow displacement `x + nx*shift` (conflict wobble) later without
  recomputing anything.
- `line(from, to, y)` dense sample; `zip` path = straight run + curve resampled at 1px for a
  smooth head lookup; `commitS = (x - startX) / zip.length` gives each commit's arc position.
- `pointAt(points, s)` = binary search on `s` — constant-time lookup of the moving head.
- Layout formula is normalized to width: `mergeX = round(width * (0.5 + 0.42*(i+1)/count))`,
  `tipX = mergeX - max(56, width*0.17)`, so the scene scales with container width from 320px up.

Ledger's `sceneGeometry(width)` is equally declarative: `cw=74, ry=8.5, top=62, body=56,
inset=30`; the arch is a quadratic bezier `p0/c/p1` with `archPoint(g, u)`.

Everything time-dependent is a pure function of `(progress, clock, geometry)`, so a resize (or a
re-mount) is a clean recomputation with no leftover state.

## 6. rAF loop hygiene (production bits worth copying)

- `ResizeObserver` on the parent + `Math.min(devicePixelRatio, 2)` + `ctx.setTransform(dpr,0,0,dpr,0,0)`.
- `IntersectionObserver` sets `visible`; the rAF loop keeps running but returns early — cheap
  pause when off-screen.
- Theme colors are **sampled, not hardcoded**: `parseColor(getComputedStyle(canvas).color)` via a
  1×1 probe canvas (works with any CSS color, including `oklch`/`var()`), re-sampled every 30
  ticks so a theme switch is picked up. Accent triads are hex constants (`LANE_TONES`,
  `UP #10b981`, `DOWN #f59e0b`, `FAIL #ef4444`).
- Color transitions are **RGB lerps in code** (`mix(a, b, t)` with clamp, emitted as
  `rgb(r g b)`), so a tone->green->red handoff is smooth without CSS transitions inside canvas.
- `useReducedMotion()` is threaded into *every* animation: `instant = { duration: 0 }`, plus
  `clock += 0` (ledger freezes wobble/slosh) and `wobble = reduceMotion ? 0 : 1` (merge).
  Reduced motion still shows the final state and advances progress quickly (ledger scales
  duration ×0.2, merge 0.05s per step).
- All `animate()` controls are pushed into a `controls` array and `.stop()`-ed in cleanup;
  async loops check a `cancelled` flag after every `await`.

## 7. Micro-detail catalogue (what makes it feel crafted)

- **3×3 dot glyphs** (`DotMark`/`DotNode`): 9 cells in a CSS grid, 2.5–3px squares with
  `gap 1.5px`/`gap-px`, rounded 0.5px. Patterns are index arrays: `RING [0,1,2,5,8,7,6,3]`,
  `CROSS [0,2,4,6,8]`, `FULL all`, `PLUS [1,3,4,5,7]`; unlit cells stay as `opacity 0.12–0.14`
  ghosts (this is what sells "pixel display" vs "icon").
- **Chase spinner**: iterate the RING in order, `opacity [0.2,1,0.2]`, `delay: order*0.09`,
  `duration 0.72`, `ease linear`, infinite.
- **5×5 phase glyph**: 25 cells, per-phase lit index lists (`GLYPHS`, 25 bits as ASCII art rows in
  ledger `done/down/failed/pending/up`), size 3.5px, `gap 2px`, lit cells pulse with a row
  stagger `delay: (waves) * 0.1`; unlit cells `opacity 0.1, scale 0.85`.
- **Rolling odometer digit** (`RollingDigit`): a column of 10 digits in `overflow-hidden`
  `h-[1.2em] w-[0.62em]`, translated to `y: -value * 1.2em` with `{ stiffness: 260, damping: 26 }`.
- **Shared-layout HEAD ring** (`HeadRing` + `LayoutGroup` + `layoutId="migration-head"`): the
  marker is a single 21px box with 4 corner 2px dots (replicated by 4 rotated wrappers), rendered
  inside whichever row is head; Motion's layout animation *glides* it between rows
  (`{ stiffness: 420, damping: 36 }`). Clean way to move a highlight across a list.
- **Dotted rails with fill** (`Rail`/`RailFill`): 2px wide span, CSS dot pattern
  `radial-gradient(circle at center, color 0.85px, transparent 1.1px)`, `backgroundSize 2px 4px`.
  Filled portion animates with `height: calc(amount * (100% - 25.5px))` where 25.5px is the row
  header height — the rail is split into a top stub (`h-[9.5px]`) + bottom run so the fill can
  grow from the node center precisely.
- **Micro copy transitions**: every changing label uses `AnimatePresence mode="popLayout"` with
  `initial={{ filter: "blur(2px)", opacity: 0, y: 4 }}` → `{ filter: "blur(0px)", opacity: 1 }`,
  `duration 0.2`. Blur-in/out instead of slide is what gives the "crisp terminal" feel.
- **Error shake**: `animate={{ x: [0,-5,4,-2,0] }}`, `duration 0.36` on the fail detail block.
- **SQL typing caret**: inline-block 5px×1.05em bar at 0.9 alpha while typing, pulsing 0.5
  after; SQL keyword highlighting is a regex split (`KEYWORDS`) with odd/even tokens styled
  foreground vs muted — 20 tokens, zero parser.
- **SVG linework over the dithered field**: cylinder outlines live in SVG (1.2px stroke,
  dashed bands `strokeDasharray "1.5 3"`, `strokeOpacity 0.18–0.45`, highlight strokes at 0.05–
  0.1, tiny `r=1.6` status dot at the bottom corner). Canvas = pixels, SVG = precision.
- **Dithered bar cells** (see §3) give a 2-row pixel meter instead of a solid bar.
- **Copy density**: everything mono `10–12.5px`, `tabular-nums` on every changing number,
  uppercase never used, status words short (`Queued/Merging/Merged/Conflict`,
  `Pending/Applied/Failed`).

## 8. Accessibility / semantics that come for free

- A visually hidden `<p aria-live="polite">` carries the one-line status summary (merge
  `summary`, ledger `status`) so screen readers hear phase changes without the visual noise.
- Glyph widgets are `role="img"` + `aria-label` + `title`.
- `prefers-reduced-motion` is not an afterthought: it's the same `instant` object spread into
  every transition and a `reduceMotion` branch in every canvas computation.
- The whole animated scene is `aria-hidden="true"`; the legible value is always in text.

## 9. What transfers to a Ratatui / terminal TUI

1. **Pitch = fractional cell.** Terminal cells are ~1:2, so the equivalent of `PITCH 3 / CELL 2`
   is: one logical pixel = one cell, drawn with `█▓▒░` (shade dither) or half-blocks `▀▄`, or
   2×4 dots per cell via Braille (`U+2800`) for thin rails/curves. Our `welcome.rs` dot-matrix
   already uses this "only lit dots, no grid noise" rule; keep one pitch constant in one module.
2. **Buffer + quantize before styling.** Holding `alpha: Vec<f32>` + `lit: Vec<bool>` and then
   bucketing by `level = round(alpha * (LEVELS-1))` maps directly onto "build spans by merging
   equal styles" — style writes are the expensive part in a terminal too, and one bucketed pass
   yields at most `LEVELS*2` style runs per row if you sort/scan row-major.
3. **Single scalar per scenario.** For a merge/migration style progress widget, drive one
   `progress` (0..N or 0..1) and derive every glyph/rail/percentage from it; only recompute
   state on threshold crossings. This keeps our TUI event loop at 20 fps only while animating,
   which we already do for the spinner.
4. **Precompute geometry with arc-length + normals.** Any dotted curve (rails, wave, arc) should
   be sampled once per resize to points with `(x, y, nx, ny, s)` then indexed by `s` — this
   avoids per-frame trig and makes speed uniform along curves, which is exactly what makes the
   head move evenly around a bezier. In a terminal, geometry is in *columns/rows* (character
   aspect 1:2 — apply a y-scale ×2 before sampling so circles look round).
5. **4×4 Bayer for shade choice.** `BAYER[(r%4)*4 + (c%4)]` quantized to ~4–8 shades maps
   straight onto `░▒▓█`; that is the terminal version of the dithered shadow/liquid texture and
   it reads as deliberate texture, not noise.
6. **Choreography constants as names.** Adopt the habit of named time shares
   (`TYPE_SHARE`, `FAIL_POINT`, `BRANCH_PAUSE`, `STOP_ON_CURVE = 0.46`) instead of magic
   multipliers sprinkled in code — it is what makes the animations tunable in seconds.
7. **Honor reduced motion / no-color.** Match `NO_COLOR` and a reduced-motion setting to
   `instant` paths; keep a screen-reader-equivalent text line (a status line we already have in
   the footer) as the source of truth.
8. **Two-tier text rendering.** Keep all sharp text out of the pixel layer (plain spans with
   bold/dim/reverse) and only use the pixel layer for soft marks — this is the same
   "canvas = soft pixels, DOM/SVG = crisp text" split as the web components.

## 10. Anti-patterns to avoid

- Don't animate per-cell React state / per-cell span styles per frame (Skecher renders canvas
  pixels; in the TUI, rebuild the whole item's `Line`s once per frame and let ratatui diff).
- Don't compute trig/bezier inside the draw function; cache the sampled geometry on resize.
- Don't use hardcoded colors; sample the theme (web: `getComputedStyle` probe; TUI: our existing
  semantic ANSI styles) and lerp only accents.
- Don't make unlit pixels fully invisible in textured fields: `0.10–0.14` ghost alpha (or a
  dim `·` in terminal) is what communicates "grid/display".
- Don't let a single animation's duration depend on wall-clock assumptions — derive it from data
  (commit count, row count, migration duration) as both components do.


## 11. Terminal reality check (why the character version looked bad)

Tried the Skecher surface in terminal cells (1 cell = 1 "pixel"): it reads as noise. Reasons:

1. **A cell is ~8×16 real pixels.** The whole Skecher look lives at `PITCH 3 / CELL 2` with a 1px
   gutter — that is subpixel detail. Drawing `░▒▓█` per cell makes each "dot" 8×16px; dithering at
   that scale is dirt, and the gutter logic means nothing.
2. **Alpha is not a glyph.** `opacity 0.12` ghost vs `1.0` lit is a continuous brightness
   difference in canvas; `·` vs `●` is a *shape* change (different ink, different bbox). So the
   unlit grid reads as a second symbol and the panel gets busy.
3. **Shade blocks ≠ coverage.** `░▒▓█` are not 25/50/75/100% ink in most fonts and sit on the
   baseline; adjacent shades band hard instead of blending.
4. **No palette.** Our TUI follows the terminal theme (default fg + dim/bold/reverse + a few
   semantic ANSI colors, per GOAL.md). Skecher's craft is 5–12% alpha ramps, glows and RGB-lerp
   hue mixes — those simply don't exist in 16 semantic colors; faking them adds noise.
5. **Cell aspect is 1:2**, so anything drawn in cells is vertically stretched while Skecher's
   geometry is square.
6. **Density.** Its scenes are ~420×156 CSS px of fine marks under crisp text. The same structure
   (3 lanes + 6 curves + 12 labels) cannot fit in 60×12 cells; it becomes a tangle.

What actually works:
- **Braille `U+2800` = 2×4 square pixels per cell** (dot pitch ≈ square when the cell is 1:2).
  Bayer dithered gradients and a dithered-edge progress bar in Braille look genuinely smooth;
  this is the only real way to get sub-cell pixels.
- **Keep terminal-native primitives:** box-drawing rails `┄ ┆ ╱╲`, `● ◉ ○` heads, `░▒▓█` only for
  *bar length* fill (not texture), text as text.
- **Only lit dots, no ghost grid** (same rule as our `welcome.rs`); two brightness levels
  (dim / normal), not twelve.
- **Few, wide, evenly spaced lines** — terminals read as rhythm, not texture.
- Transfer the *structure* (single scalar → derived state, precomputed geometry, threshold
  crossings, named time-shares), not the *surface* (dither/alpha/glow).


## 12. Adopted: braille `dot code` wordmark (welcome)

Terminal-native translation of the Skecher idea, implemented in `crates/tui/src/welcome.rs`:

- 5×7 glyphs (`d o t c e`) scaled 2× (every stroke a 2×2 dot block), 2-dot letter gap, 6-dot
  word gap → 86×14 dot grid → **43 braille cells × 4 rows** (empty cells stay plain spaces so
  copy/paste is clean).
- Three brightness tiers instead of twelve: base `Cyan`(36), halo `LightCyan`(14), core
  `LightCyan + BOLD`. One diagonal band, 64-tick sweep (3.2 s at 20 fps) + 12-tick rest; band
  half-width 4.6 cells, core 1.8, tilt 1.15 cells/row. Equal-brightness runs coalesce into
  spans (the "bucket then style" idea at span level).
- Event loop redraws on tick only while `app.items.is_empty()` (idle welcome); glyph shapes are
  tick-invariant, only styles move (tested).

Rejected after trying: per-cell `░▒▓█` / Bayer dithering (reads as noise), checkerboard erosion
wave (destroys letterforms), sine undulation at dot level (rounding shakes the glyphs apart).
Braille sub-cell dots are the only pixel medium a terminal has; colour carries the motion.


## 13. 3D wordmark via braille (adopted for the welcome)

Braille at dot resolution is a real pixel grid, so 3D works without a graphics layer:

- **Voxels**: extrude the 2D wordmark dot grid 4 layers deep (`86×14×4`), each voxel gets its
  outward normal from empty neighbours (a cheap 6-neighbour test).
- **Projection**: yaw `θ = 0.42·sin(tick·0.05)`, perspective `scale = 200 / (rz + 230)`, z-buffer
  picks the nearest voxel per raster pixel; raster is 96×20 dots → 48×5 braille cells, trimmed
  to 4 rows.
- **Shading = dither, not alpha**: faces turned to the camera (`nz < -0.55`) draw solid
  (lightcyan + bold); extrusion faces are Bayer-dithered at 62% or 34% lambert density in cyan.
  That two-tier scheme is what reads as a lit face plus screened depth — a grayscale mapping
  fails (the whole word turns to holes).
- Camera looks `+z`, so the visible front face normal is `nz = -1`: getting this sign wrong makes
  the front dithered and the sides solid.
- Per frame cost is ~1.5k voxels + 2k raster pixels: fine at 20 fps; geometry/occupancy is built
  once in a `LazyLock`.
