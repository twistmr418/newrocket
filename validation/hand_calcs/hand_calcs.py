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

# Semi-infinite solid, convective surface (Carslaw & Jaeger; Incropera eq. 5.60):
# (Ts - Ti)/(Tr - Ti) = 1 - exp(h^2 a t / k^2) erfc(h sqrt(a t) / k)
k, rho, c, h, Ti, Tr, t = 0.35, 1200.0, 1110.0, 200.0, 290.0, 600.0, 20.0
a = k / (rho * c)
beta = h * math.sqrt(a * t) / k
Ts = Ti + (Tr - Ti) * (1 - math.exp(beta**2) * math.erfc(beta))
print("semi_infinite_surface", Ts, "penetration_depth_m", 4 * math.sqrt(a * t))

# Stagnation conditions and stagnation-point h (sphere, cylinder)
def mu(T): return 1.458e-6 * T**1.5 / (T + 110.4)
def stag(T, p, M):
    g = 1.4
    T0 = T * (1 + 0.2 * M * M)
    if M <= 1:
        p0 = p * (1 + 0.2 * M * M) ** 3.5
    else:
        p0 = p * ((g + 1) * M * M / 2) ** (g / (g - 1)) * ((g + 1) / (2 * g * M * M - (g - 1))) ** (1 / (g - 1))
    return T0, p0
for (T, p, M, Rn, C, sweep) in [(288.15, 101325.0, 2.0, 0.002, 0.763, 0.0), (216.65, 5474.9, 3.0, 0.0015, 0.570, math.radians(30))]:
    T0, p0 = stag(T, p, M)
    rho0 = p0 / (R * T0)
    dudx = math.sqrt(2 * (p0 - p) / rho0) / Rn
    hs = C * 0.71 ** -0.6 * math.sqrt(rho0 * mu(T0) * dudx) * 1004.685 * math.cos(sweep) ** 1.5
    print("stagnation", M, "T0", T0, "p0", p0, "h", hs)
