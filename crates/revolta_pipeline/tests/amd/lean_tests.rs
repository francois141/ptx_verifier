//! Each fixture kernel's symbolic outputs stated against the formula in
//! `amd/success/<name>.spec`, as a Lean challenge written to `target/lean/<name>.lean`
//! (`just extract-lean`).

use crate::common;

use std::collections::HashMap;
use std::path::Path;

use common::amd::array;
use rug::Rational;
use revolta_amd_analysis::OutputType::F32;
use revolta_amd_analysis::{ArrayDef, ArrayKind};
use revolta_lean::{Claim, Domain, LeanModule, to_lean};
use revolta_spec::extract_expressions_from_spec;

/// Within 1/1000 rather than equal: past `a > 87.34` the kernel rescales by f32(e^-64), not e^-64.
/// Every element states the same proposition of its own input, so one definition states them all.
#[test]
fn the_sigmoid_kernel_is_stated_within_a_thousandth_of_its_formula() {
    let arrays = [
        array("a", 0x10000, ArrayKind::Input),
        array("out", 0x20000, ArrayKind::Output(F32)),
    ];
    let claim = Claim::Within(Rational::from((1, 1000)));
    let lean = write_challenge("sigmoid", &arrays, &claim)
        .unwrap_or_else(|error| panic!("sigmoid: {error}"));

    let last = common::amd::WORKITEMS - 1;
    assert_eq!(lean.statements, 1);
    assert_eq!(lean.text.matches("\ndef out_0 : Prop :=").count(), 1);
    assert_eq!(lean.text.matches("| ≤ (0.001 : ℝ)\n").count(), 1);
    assert!(lean.text.contains(&format!(
        "`out[0]` to `out[{last}]`; at `out[0]`, `v0` is `a[0]`"
    )));
}

/// Kernel `name`'s outputs against `amd/success/<name>.spec` (dim `N` = the work-item count),
/// written to `target/lean/<name>.lean` and returned.
fn write_challenge(name: &str, arrays: &[ArrayDef], claim: &Claim) -> Result<LeanModule, String> {
    let fixture = format!("success/{name}");
    let candidate = common::amd::outputs(&fixture, arrays)?;
    let path = common::amd::fixture(&fixture).with_extension("spec");
    let source =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let dims = HashMap::from([("N".to_string(), u64::from(common::amd::WORKITEMS))]);
    let baseline = extract_expressions_from_spec(&source, &dims)
        .map_err(|e| e.to_string())?
        .lower()
        .unwrap();

    let checked: Vec<String> = baseline.outputs.iter().map(|(a, _)| a.clone()).collect();

    let lean = to_lean(
        &candidate,
        &baseline,
        &checked,
        claim,
        &Domain::AllReals,
        "RevoltaChallenge",
    )
    .map_err(|e| e.to_string())?;

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/lean");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.lean"));
    std::fs::write(&path, &lean.text).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(lean)
}
