"""The largest error of each approximation kernel's Lean statement, in 80-digit arithmetic.

Each `MODELS` entry restates one kernel's Lean challenge (as `volta.prove_lean` writes it, the
kernel's own arithmetic over the reals: `2^y` is `exp(y log 2)`, its float32 constants exact) as a
function of the statement's one real variable, the element `v0` or the GEMM's pre-activation,
beside the spec it is claimed within `epsilon` of. `max_error` searches the claimed domain for
the largest difference, so no `epsilon` below it can be proved. `approximation_table.py` checks
each model against Volta's own expressions before trusting it.
"""

from dataclasses import dataclass
from decimal import Decimal, getcontext, localcontext
from fractions import Fraction
from typing import Callable

getcontext().prec = 80

D = Decimal
LN2 = D(2).ln()
LOG2E_F32 = D(12102203) / D(2) ** 23
F32_MAX_EXP_GUARD = D("87.3365478515625")
EXP_NEG64_F32 = D(3330985) / D(2) ** 114


def q(numerator: int, power: int) -> Decimal:
    return D(numerator) / D(2) ** power


def exp2(y: Decimal) -> Decimal:
    return (y * LN2).exp()


def exp(y: Decimal) -> Decimal:
    # Past e^-400 a value is far below every tolerance; it underflows no comparison here.
    return D(0) if y < -400 else y.exp()


def horner(coefficients, t: Decimal) -> Decimal:
    acc = coefficients[0]
    for c in coefficients[1:]:
        acc = acc * t + c
    return acc


def tanh(x: Decimal) -> Decimal:
    e = exp(2 * x)
    return (e - 1) / (e + 1)


def erf(x: Decimal) -> Decimal:
    """`2/sqrt(pi) * integral_0^x e^(-t^2) dt`: its Taylor series below 6, else 1 - erfc."""
    if x < 0:
        return -erf(-x)
    if x > 6:
        # erfc(6) < 2.2e-17, and erfc(x) <= e^(-x^2) / (x sqrt(pi)) beyond.
        return D(1) - exp(-x * x) / (x * PI.sqrt())
    with localcontext() as context:
        context.prec = 120
        term, total, n, x2 = x, x, 0, x * x
        while abs(term) > D(10) ** -100:
            n += 1
            term = -term * x2 / n
            total += term / (2 * n + 1)
        return +(2 / PI.sqrt() * total)


def _pi() -> Decimal:
    """Machin's formula."""
    with localcontext() as context:
        context.prec = 100

        def arctan_inverse(k: int) -> Decimal:
            x, x2 = D(1) / k, D(1) / (k * k)
            term, total, n = x, x, 1
            while abs(term) > D(10) ** -95:
                term *= -x2
                total += term / (2 * n + 1)
                n += 1
            return total

        return 4 * (4 * arctan_inverse(5) - arctan_inverse(239))


PI = _pi()
INV_SQRT2_F32 = q(11863283, 24)
INV_SQRT2_F64 = D(Fraction(0.7071067811865476).numerator) / D(Fraction(0.7071067811865476).denominator)


def tanh_kernel(v: Decimal) -> Decimal:
    x0, x1 = abs(v), v * v
    if x0 < q(5033165, 23):
        p = horner([q(4225089, 28), q(-7020119, 27), q(8935745, 26), q(-11184621, 25)], x1)
        return p * x1 * v + v
    if x0 >= D("9.010913848876953125"):
        x2 = D(1)
    else:
        x2 = (1 / (exp2(x0 * D("2.8853900432586669921875")) + 1)) * -2 + 1
    return -abs(x2) if v < 0 else x2


LOGF = [q(-8736807, 26), q(4726011, 25), q(-4076403, 25), q(9382229, 26), q(-11196601, 26),
        q(13430027, 26), q(-8388497, 25), q(1398095, 22), D("-0.5")]


def softplus_kernel(v: Decimal) -> Decimal:
    x0 = exp2(v * LOG2E_F32) + 1
    x1 = x0 * 8388608 if x0 < D(2) ** -126 else x0
    adjustment = D(-23) if x0 < D(2) ** -126 else D(0)
    x2 = D(((x1 / q(11184811, 24)).ln() / LN2).to_integral_value(rounding="ROUND_FLOOR"))
    x3 = x1 * exp(-x2 * LN2) - 1
    return (8388608 * x2 * D(2) ** -23 + adjustment) * D("0.693147182464599609375") \
        + (x3 * horner(LOGF, x3)) * x3 + x3


ERFF_SPLIT = D("1.0029599666595458984375")
ERFF_UPPER = [q(2257551, 37), q(-16081081, 35), q(11305995, 31), q(-4604081, 27),
              q(5143683, 25), q(7686591, 23), q(5270561, 23)]
ERFF_LOWER = [q(5829813, 36), q(-440937, 29), q(5597941, 30), q(-14425063, 29),
              q(15145135, 27), q(-3155179, 23), q(8615379, 26)]


def gelu_erf_kernel(v: Decimal) -> Decimal:
    x0 = v * INV_SQRT2_F32
    x1 = abs(x0)
    big = x1 >= ERFF_SPLIT
    x2 = x1 if big else x0 * x0
    x3 = -x2 if big else x0
    x4 = horner(ERFF_UPPER if big else ERFF_LOWER, x2) * x3 + x3
    if x1 < ERFF_SPLIT:
        e = x4
    else:
        x5 = 1 - exp2(x4)
        e = -abs(x5) if x0 < 0 else x5
    return v * D("0.5") * (e + 1)


AS_ERF = [D("1.0614054203033447265625"), q(-12189923, 23), q(11923683, 23), q(-4773063, 24),
          q(4275331, 24)]


def gelu_erf_as_kernel(v: Decimal) -> Decimal:
    x0 = v * INV_SQRT2_F32
    x1 = abs(x0)
    x2 = 1 / (x1 * q(10992133, 25) + 1)
    x3 = -exp2(x1 * (0 - x1) * LOG2E_F32) * (x2 * horner(AS_ERF, x2)) + 1
    return v * D("0.5") * ((x3 if x0 >= 0 else 0 - x3) + 1)


def gelu_erf_spec(v: Decimal) -> Decimal:
    return D("0.5") * v * (1 + erf(v * INV_SQRT2_F64))


SQRT_2_OVER_PI = q(7186705221432913, 53)
GELU_CUBIC = q(6444110634811895, 57)


def gelu_tanh_spec(s: Decimal) -> Decimal:
    return D("0.5") * s * (1 + tanh(SQRT_2_OVER_PI * (s + GELU_CUBIC * s * s * s)))


def cutlass_gelu_tanh_kernel(s: Decimal) -> Decimal:
    x1 = exp(s * ((s * q(9577081, 28)) * s + q(6693141, 23)) * 2)
    return (s * ((x1 - 1) / (x1 + 1)) + s) * D("0.5")


def sigmoid_kernel(s: Decimal) -> Decimal:
    guarded = F32_MAX_EXP_GUARD < s
    x1 = exp2(LOG2E_F32 * (64 - s if guarded else -s))
    return 1 / ((EXP_NEG64_F32 * x1 if guarded else x1) + 1)


def silu_kernel(s: Decimal) -> Decimal:
    guarded = F32_MAX_EXP_GUARD < s
    x1 = exp2(-LOG2E_F32 * (s - 64 if guarded else s))
    return 1 / (1 + (EXP_NEG64_F32 * x1 if guarded else x1)) * s


@dataclass(frozen=True)
class Model:
    kernel: Callable[[Decimal], Decimal]
    spec: Callable[[Decimal], Decimal]
    # The claimed domain |x| <= bound, and the thresholds where a piece starts.
    bound: Decimal
    breaks: tuple = ()
    # Past `bound` (when it is not the claim's own), the error only shrinks: see `tails`.
    claim_bound: str | None = None


MODELS: dict[str, Model] = {}


def register(name: str, model: Model) -> None:
    MODELS[name] = model


register("tanh", Model(tanh_kernel, tanh, D(40),
                       (q(5033165, 23), D("9.010913848876953125"))))
register("softplus", Model(softplus_kernel, lambda v: (1 + exp(v)).ln(), D(88), (),
                           claim_bound="88"))
register("gelu_erf_as", Model(gelu_erf_as_kernel, gelu_erf_spec, D(40)))
register("gelu_erf", Model(gelu_erf_kernel, gelu_erf_spec, D(40),
                           (ERFF_SPLIT / INV_SQRT2_F32,)))
register("cutlass/gelu_tanh", Model(cutlass_gelu_tanh_kernel, gelu_tanh_spec, D(40)))
register("composable_kernel/sigmoid", Model(sigmoid_kernel, lambda s: 1 / (1 + exp(-s)), D(200),
                                            (F32_MAX_EXP_GUARD,)))
register("opencl/silu", Model(silu_kernel, lambda s: s / (1 + exp(-s)), D(200),
                              (F32_MAX_EXP_GUARD,)))


def triton_gelu_tanh_kernel(s: Decimal) -> Decimal:
    x1 = exp(((s * (s * (s * q(12003091, 28)))) + s) * q(6693141, 23) * 2)
    return (s * D("0.5")) * ((x1 - 1) / (x1 + 1) + 1)


register("triton/gelu_tanh", Model(triton_gelu_tanh_kernel, gelu_tanh_spec, D(40)))


def error(name: str, x: Decimal) -> Decimal:
    model = MODELS[name]
    return abs(model.kernel(x) - model.spec(x))


def max_error(name: str, step: Decimal = D("0.01")) -> tuple[Decimal, Decimal]:
    """The largest error over `[-bound, bound]` and where: a grid, each local maximum then
    refined, and both sides of every threshold."""
    model = MODELS[name]
    n = int(2 * model.bound / step)
    points = [-model.bound + i * step for i in range(n + 1)]
    errors = [error(name, x) for x in points]
    candidates = [i for i in range(len(points))
                  if errors[i] >= max(errors[max(i - 1, 0)], errors[min(i + 1, n)])]
    candidates = sorted(candidates, key=lambda i: errors[i], reverse=True)[:12]
    best = max((errors[i], points[i]) for i in range(len(points)))
    for i in candidates:
        low = max(points[i] - step, -model.bound)
        high = min(points[i] + step, model.bound)
        best = max(best, refine(name, low, high))
    tiny = D(10) ** -30
    for b in model.breaks:
        for x in (b - tiny, b, b + tiny, -b - tiny, -b, -b + tiny):
            best = max(best, (error(name, x), x))
    return best


def refine(name: str, low: Decimal, high: Decimal) -> tuple[Decimal, Decimal]:
    """A local maximum of the error on `[low, high]` by repeated finer grids."""
    best = (error(name, low), low)
    for _ in range(18):
        step = (high - low) / 20
        points = [low + i * step for i in range(21)]
        best = max(best, *((error(name, x), x) for x in points))
        bound = MODELS[name].bound
        low, high = max(best[1] - step, -bound), min(best[1] + step, bound)
    return best


def evaluate_vexpr(text: str, inputs: dict[tuple[str, int], Decimal], array: str, index: int):
    """One output element of a `.vexpr` file (Volta's lowered expressions) at `inputs`."""
    values: dict[str, Decimal | bool] = {}
    root = None
    for line in text.splitlines():
        words = line.split()
        if not words or words[0].startswith("#") or words[0] == "volta-expr":
            continue
        if words[0] == "out":
            if words[1] == f'"{array}"' and int(words[2]) == index:
                root = words[3]
            continue
        name, op, args = words[0], words[2], words[3:]
        a = [values.get(w) for w in args]
        if op in ("int", "real"):
            text_value = args[0]
            if text_value in ("inf", "-inf"):
                values[name] = D(text_value.replace("inf", "Infinity"))
                continue
            n, _, d = text_value.partition("/")
            values[name] = D(n) / D(d or 1)
        elif op == "elem":
            values[name] = inputs.get((args[0].strip('"'), int(args[1])), D(0))
        else:
            values[name] = OPERATIONS[op](*a)
    return values[root]


def _floor(x):
    return D(x).to_integral_value(rounding="ROUND_FLOOR")


OPERATIONS = {
    "add": lambda a, b: a + b, "sub": lambda a, b: a - b, "mul": lambda a, b: a * b,
    "div": lambda a, b: a / b, "neg": lambda a: -a, "abs": abs, "exp": exp,
    "log": lambda a: a.ln(), "floor": _floor, "tofloat": lambda a: a,
    "lt": lambda a, b: a < b, "le": lambda a, b: a <= b, "gt": lambda a, b: a > b,
    "ge": lambda a, b: a >= b, "eq": lambda a, b: a == b,
    "select": lambda c, a, b: a if c else b, "erf": erf, "sqrt": lambda a: a.sqrt(),
}
