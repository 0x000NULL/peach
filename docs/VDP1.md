# VDP1: how a quadrangle covers pixels (our written rule)

The VDP1 User's Manual (ST-013, §1.1-1.2 pp.8-10) draws every part as lines and shows the hole
filling of quadrangle lines (p9 Fig 1.6), but gives no arithmetic. This is Peach's rule,
written out so it can be tested on its own (`peach-core/src/vdp1/draw.rs`, test
`distorted_sprites_cover_by_the_written_rule`). The choices in it are recorded in CLEAN-ROOM
("Choices on ambiguities"). It covers distorted sprites, polygons, and normal and scaled
sprites (which are quadrangles with axis-aligned edges).

## Terms

- A quadrangle has vertices A, B, C, D in command-table order. Its **left edge** runs A to D
  and its **right edge** B to C.
- `steps(P, Q) = max(|Qx - Px|, |Qy - Py|)`.
- `point(P, Q, k, m)` for `0 ≤ k ≤ m` is `P + (Q - P)·k/m` with each coordinate **rounded half
  up** (towards +∞ at exactly one half). When `m = 0` it is `P`.

## The rule

1. The quadrangle is drawn as `n = max(steps(A, D), steps(B, C)) + 1` lines.
2. Line `i` (`0 ≤ i < n`) runs from `L = point(A, D, i, n - 1)` to `R = point(B, C, i, n - 1)`.
3. A line from L to R has `m + 1` points, `m = steps(L, R)`. Point `k` is `point(L, R, k, m)`
   and is drawn.
4. **Hole filling:** when point `k` (k ≥ 1) differs from point `k - 1` in both X and Y (a
   diagonal step), the pixel at (X of point k, Y of point k - 1) is drawn too. It takes point
   k's color.
5. The quadrangle covers the union of every pixel drawn by every line, before clipping. Clipping
   (system clip, user clip, the framebuffer's edges) then removes pixels one by one. It never
   changes which pixels the lines visit.

A pixel can be visited more than once (lines overlap where the edges converge). Coverage is the
set, not a count. Colors, end codes, transparency, mesh, high-speed shrink and color
calculation can stop a covered pixel from being written, but they don't change coverage. The
rule's test uses an opaque texture with end codes off so the two coincide.

## Consequences the rule implies

- A rectangle with edges on the axes covers exactly its inclusive pixel rectangle, so a normal
  sprite of W x H covers W x H pixels.
- Four equal vertices cover one pixel (p127: the minimum size).
- A self-intersecting ("bow-tie") quadrangle still covers the union of its lines. Lines near
  the crossing are short, so it covers the crossing point but not the empty triangles.
- With A = B and C = D the lines have one point each, so it covers the segment from A to D
  stepped as one line.
