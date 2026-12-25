# A bevel that ends at a corner of four faces or more

One beveled edge ends at corner `v`; at least four faces meet there. Names: `u`, the unit direction from `v` along the edge. F1 and F2, the faces beside it. Going round `v` from F1 to F2 on the far side: G1 ... Gk, with k of 2 or more. `d1`, the plain edge between F1 and G1; `d2`, the one between Gk and F2; `g`, any other edge at `v`. `w`, the width. `a1`, `a2`, the angles from `u` to `d1` in F1 and to `d2` in F2. `t`, the angle between F1 and F2 square to the edge.

## What is built
The cut line in F1 runs `w` from the edge and meets `d1` at P1 = v + d1 * w / sin a1. P2 on `d2` likewise. The strip ends on the plane E through `v`, `d1` and `d2`; a flat face in E, the **cap**, closes it: `v`, P1, the strip's end from P1 to P2.
- F1 and F2 lose `v` and get P1 and P2.
- G1 and Gk keep `v` and their shape, and get P1 and P2 on a straight side. The faces between them are not touched.
- E doesn't depend on `w`, so `plan.rs` fixes it.

## The strip can always end on E
E runs along the edge only if det(u, d1, d2) = 0. That determinant is sin a1 * sin a2 * sin t. The plan refuses edges bent less than 1 degree, and P1 and P2 need sin a1, sin a2 > 0. So for flat faces it is never 0: "the plane along the edge" can't happen on its own. The code still asks, as a face grown over nearly flat triangles isn't quite flat.
P1 and P2 are worked out from `d1` and `d2`, not from E, so a gentle bend costs them no accuracy.

## When the cap is right
Cut the surface with a small sphere about `v`. Each edge becomes a point, each face an arc between two points: a closed polygon that doesn't cross itself, `u, d1, g..., d2`. The cap is the arc from `d1` to `d2`, and the bevel takes the point `u` out. That is cutting an **ear** off a polygon, and it is right exactly when the triangle (u, d1, d2) has no other point of the polygon in it or on its new side:
- Both sides beside `u` are shorter than half a circle (a1, a2 < 180 degrees).
- No other edge at `v` lies in the triangle. Then no arc crosses the new side: it can't cross the two old ones, and two arcs shorter than half a circle cross at most once, so an arc that goes in must end inside. A face wider than 180 degrees at `v` counts by its triangles' edges, each arc then being short.

The ear is inside the hull for a convex edge (the wedge is taken off) and outside for a concave one (it is filled in). So the cap faces along `u` for a convex edge and against it for a concave one, and its sides run against those of G1 and Gk.

| Corner | |
|---|---|
| Convex, any number of faces | Always an ear: the polygon is convex |
| Concave edge, all else concave | The same from the other side |
| Mixed | By the test. A ridge or a valley between G's that comes into the triangle refuses |
| Ring of a loft, one long edge beveled | E is the section's own plane: the cap lies square across |

Further out than the small sphere, a wide bevel's cap may meet a G face that turns back (a short `g`, then a wall). So the finished cap is held against the edges of all G faces; where one pierces it the width is too great, and the hint looks for one that fits. At a small enough width the sphere's answer holds. P1 and P2 past the end of their plain edges are the ordinary "too wide".

## What is taken
For a chamfer the wedge has the section A = w^2 sin t / 2, and its volume is A times the mean of its three long sides: L, L - w cot a1 - (the same at the other end), and L - w cot a2 - (the same). The cases beside the code use this.

## Where it refuses
1. **F1 or F2 turns by 180 degrees or more at `v`:** the cut line never meets the plain edge.
2. **No room behind the cap:** another edge at `v` lies in the triangle, or the G faces come within 10 degrees of the cap (`END_ROOM_DEG`, a choice). With G1 and Gk in E itself (an end face in two paints, split from the corner) the cap would lie on them, folded flat. Just off E it would leave a blade that thin. What is wanted there is the strip running out through those faces, each cut by its part of the end; that is another construction and isn't here.
3. **An open edge at `v`:** there is no going round. (An edge of three faces or more there is refused before, by `BadEdges`.)
4. **A cap under 3 mm high,** as any thin piece: a gentle bend with a narrow width. The hint gives a width or fewer segments. A round's cap is thin at its two tips by nature; its triangles are judged by the whole face (hull/thin.rs).
5. **G1 or Gk touches `v` twice,** as any face whose outline meets itself.

Not looked for: a middle face that passes within 10 degrees of the cap with neither of its edges there. It meets the cap only in `v`, so the gap opens at once.

## What builds today stays the same
The bevel is first tried as if these ends didn't exist. Only when that is refused, and such an end was met, is it tried with them (`checks.rs`, `make`).
