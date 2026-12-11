use revolta_expr::arithmetic::reading::select;
use revolta_expr::symbolic_full::{ExprArena, Type, Width};

/// `0 < x ? x : 0` is `max(0, x)`, `x < 4 ? x : 4` is `min(4, x)` and `x == y ? y : x` is `x`,
/// in the standard `condition ? then : otherwise` order every frontend maps its select to.
#[test]
fn select_readings_give_the_clamp_and_the_redundant_arm() {
    let mut arena = ExprArena::new();
    let f32 = Type::Float(Width(32));
    let a = arena.intern_string("a");
    let x = arena.input_element(a, 0);
    let y = arena.input_element(a, 1);
    let zero = arena.float_from_f64(0.0).unwrap();
    let four = arena.float_from_f64(4.0).unwrap();

    let positive = arena.lt(Type::Pred, zero, x);
    let floored = select::real_arms(&mut arena, f32, positive, x, zero).unwrap();
    assert_eq!(arena.display_expr(floored), "max(0, a[0])");

    let below = arena.lt(Type::Pred, x, four);
    let capped = select::real_arms(&mut arena, f32, below, x, four).unwrap();
    assert_eq!(arena.display_expr(capped), "min(4, a[0])");

    let equal = arena.eq(Type::Pred, x, y);
    assert_eq!(select::equal_arms(&arena, equal, y, x), Some(x));
    assert_eq!(select::real_arms(&mut arena, f32, equal, y, x), None);
}
