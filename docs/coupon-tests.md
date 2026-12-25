# Coupon tests for missing material data

The materials library only holds numbers with a source. Where no source we
could reach gives a value, these tests let you measure it yourself. Put the
result in the material's TOML file with a `note` that describes the test
(see [materials/README.md](../materials/README.md)). Until then, `nr check`
reports those parts as NO DATA rather than guessing.

Still missing, and the test that settles each:

| Gap | Used for | Test |
| --- | --- | --- |
| In-plane shear modulus of your own G10/FR-4 (the library uses a close relative's) | Fin flutter (torsion stiffness) | [Strip torsion](#1-shear-modulus-strip-torsion) |
| Hot strength of your own paper tube or cardboard (the library scales by tests on plain kraft paper, to 168 °C) | Body tube and fin checks above 40 °C | [Hot three-point bend](#2-hot-strength-three-point-bend-in-an-oven) |
| Hot strength of wood above 100 °C (balsa, plywood, basswood) | Fin and centering-ring checks | Hot three-point bend |
| Hot strength of printed PLA above 50 °C | Printed fins, nose cones, rail guides | Hot three-point bend |
| Hot strength of phenolic above 93 °C, polycarbonate above 71 °C and polystyrene above 40 °C | Body tubes, fins, nose cones | Hot three-point bend |
| In-plane shear modulus of your own plywood or carbon/epoxy fins | Fin flutter | Strip torsion |

Published work that may hold these numbers, which this project could not
download to check: Kasen, MacDonald, Beekman and Schramm (1980), G-10CR and
G-11CR laminates from room temperature to 4 K (NBSIR 80-1627, p. 341);
Gerhards (1982), immediate effects of temperature on wood, Wood and Fiber
14(1); the Wood Handbook (FPL-GTR-190) chapter 5 figures on temperature;
Caulfield (1990), effect of moisture and temperature on paper (USDA Forest
Products Laboratory), which could widen the paper data. If you get a copy, the numbers can be added with that
citation instead of a test.

## General rules

- Test at least 5 coupons per temperature. Record every result. Put the
  lowest in the library with `basis = "minimum"`, or the mean with
  `basis = "typical"`, and say which in the note.
- Cut coupons from the same stock, in the direction the part is loaded (fin
  grain spanwise, tube coupons lengthwise). For printed parts, print the
  coupons with the same slicer settings, layer direction and infill as the
  part.
- Dry the coupons first (a day indoors, or 2 hours at 50 °C for paper and
  wood), because moisture changes paper and wood strength as much as heat.
- Use a calibrated thermometer with a thermocouple taped to a spare coupon
  in the oven. The oven dial is not good enough.

## 1. Shear modulus: strip torsion

Twisting a thin strip is resisted by the laminate's in-plane shear stiffness,
the same stiffness that holds a fin against flutter.

What you need: a strip of the fin stock about 25 mm wide and 250 mm long, a
vice, a light lever arm clamped to the free end (a 300 mm aluminium bar with
a hole at each end works), small weights (coins, or a luggage scale pulling
down), a laser pointer clamped to the free end, and a wall 2–3 m away.

1. Measure the width `w` and thickness `t` with calipers at 3 points and
   average them.
2. Clamp one end in the vice. Clamp the lever arm and laser at the other end
   so the laser spot falls on the wall. The free length `L` is from the vice
   jaw to the lever clamp, at least 150 mm.
3. Hang a weight `m` from one end of the lever at distance `r` from the strip
   axis, so the torque is `T = m · 9.81 · r`. Support the strip's free end
   so it can twist but not bend (a loose loop of string from above at the
   axis is enough), or hang equal and opposite weights from both ends of the
   lever.
4. Mark the laser spot before and after loading. The twist angle is
   `θ = spot movement / distance to wall` (radians, small angles).
5. Load in 3–4 steps, so the twist stays below about 5°, and fit a straight
   line through torque against angle. Its slope is `T/θ`.
6. Shear modulus: `G = (T/θ) · L / K`, with `K = (w t³ / 3)(1 − 0.630 t / w)`
   (Roark's formula for a thin rectangle, good when `w` is several times
   `t`).

Example: a 3.2 mm × 25 mm strip, 200 mm long, twisting 0.035 rad under
0.20 N·m gives `K = 2.51e-10 m⁴` and `G = (0.20/0.035) · 0.2 / 2.51e-10 ≈ 4.5
GPa`. (Illustration of the arithmetic only, not a measured value.)

Add it to `materials/library/g10-fr4.toml` as `[properties.shear_modulus]`
with the strip size, length, number of strips and the scatter in the note.

## 2. Hot strength: three-point bend in an oven

What you need: a kitchen or lab oven, two round supports (two pieces of
10 mm steel rod or dowel on a metal tray), a loading rod, a digital luggage
scale or a bucket you fill with water on a scale, a dial gauge or ruler, and
a thermocouple thermometer.

Coupons:

- Paper tube: cut lengthwise strips 15 mm wide and 120 mm long from the tube
  wall. The curve of the strip faces up.
- Cardboard, plywood, balsa, basswood, printed plastic: flat strips 15 mm
  wide, 120 mm long, at the part's thickness.

Procedure:

1. Measure each coupon's width `b` and thickness `d`. Set the supports
   `S = 80 mm` apart (or 16 times the thickness for thick stock).
2. Heat the oven with the supports and coupons inside. Wait until the
   thermocouple on a spare coupon reads the test temperature and hold it 10
   minutes (paper, wood) or 20 minutes (plastics), so the coupon is hot
   through.
3. Test in the oven if the door can stay open on a load rod, or take one
   coupon out and break it within 20 seconds, before it cools by more than a
   few degrees. Check that with the thermocouple once.
4. Press the loading rod down at mid-span, steadily, until the coupon breaks
   or, for plastics that only bend, until it has sagged 5 % of the span.
   Record the peak force `F`.
5. Flexural strength: `σ = 3 F S / (2 b d²)`.
6. Temperatures: 20, 40, 60, 80 °C for PLA (it softens near 55–60 °C), and
   20, 50, 75, 100, 125, 150 °C for paper and wood. Stop at the first
   temperature where the coupons scorch or char.

Add a `[properties.flexural_strength]` curve to the material, one point per
temperature, with the coupon size, span, hold time and count in the note.
The library never extrapolates, so the hottest temperature you tested is the
hottest one `nr check` can give a verdict at.

## Safety

Paper and wood can scorch above about 150 °C, and printed PLA and ABS give
off fumes when overheated. Work with ventilation, stay with the oven, and
stop if a coupon smokes.
