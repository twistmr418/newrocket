"""Independent hand calculations for reference cases.

Written separately from the Rust core (plain Python, no shared code) so a
mistake in one is unlikely to be repeated in the other. Run:
    python3 validation/hand_calcs/hand_calcs.py
"""
import math

GAMMA, R = 1.4, 287.05287

# Recovery temperature, Mach 2, sea-level ISA, turbulent r = Pr^(1/3), Pr = 0.71
T = 288.15
r = 0.71 ** (1 / 3)
print("recovery_turbulent_M2", T * (1 + r * 0.2 * 4))
print("stagnation_M2", T * (1 + 0.2 * 4))
r_l = math.sqrt(0.71)
print("recovery_laminar_M3_216K", 216.65 * (1 + r_l * 0.2 * 9))

# Fin flutter (Peak of Flight 291 form), 3 mm G10-like fin at 3 km
cr, ct, b, t = 0.15, 0.075, 0.10, 0.003
S = 0.5 * (cr + ct) * b
AR = b * b / S
lam = ct / cr
G = 3.0e9
P = 70108.5   # Pa, about 3 km ISA
a = 328.58    # m/s, about 3 km ISA
den = 1.337 * AR**3 * P * (lam + 1) / (2 * (AR + 2) * (t / cr) ** 3)
print("flutter_AR", AR, "flutter_V", a * math.sqrt(G / den))

# Tube: 54 mm OD, 1.5 mm wall, 2000 N compression, 150 N·m bending
D, w = 0.054, 0.0015
ro, ri = D / 2, D / 2 - w
A = math.pi * (ro**2 - ri**2)
I = math.pi / 4 * (ro**4 - ri**4)
print("tube_A", A, "tube_I", I, "tube_sigma", 2000 / A + 150 * ro / I)
# SP-8007 buckling, E = 20 GPa, nu = 0.3
Rm = (D - w) / 2
phi = math.sqrt(Rm / w) / 16
gam = 1 - 0.901 * (1 - math.exp(-phi))
print("tube_buckling", 20e9 * w / (Rm * math.sqrt(3 * (1 - 0.09))) * gam, "knockdown", gam)

# Thin skin, no radiation, analytic: T = Tr + (T0 - Tr) exp(-h t / (rho c d))
C = 2700 * 897 * 0.0015
print("thin_skin_20s", 520 + (290 - 520) * math.exp(-120 * 20 / C))

# Margin of safety
print("ms", 262e6 / (1.5 * 120e6) - 1)
