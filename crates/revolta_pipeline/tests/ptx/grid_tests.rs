//! Whole-grid outputs, CTA-local state, and unordered cross-CTA global byte effects.

use std::collections::HashMap;

use revolta_equivalence::check::EquivCheckOptions;
use revolta_graph::{AccessMode, ExecContext, Footprint, GraphConclusion, Terminal};
use revolta_pipeline::{
    EquivalenceVerdict, GridVerification, Spec, Verdict, verify_grid, verify_kernel,
};
use revolta_ptx_analysis::{
    AnalysisConfig, ArrayDef, ArrayKind, CtaId, EvalError, GridOutputsUnavailable,
    OutputsUnavailable, ParamValue,
};

use crate::common;

const GEMM: &str = include_str!("success/grid_gemm.ptx");
const MATMUL: &str = include_str!("../../../backend/revolta_equivalence/tests/specs/matmul.spec");

fn spec(source: &str, dims: &[(&str, u64)]) -> Spec {
    Spec::new(
        &revolta_spec::parse_spec(source).unwrap(),
        &dims
            .iter()
            .map(|&(key, value)| (key.to_string(), value))
            .collect::<HashMap<_, _>>(),
    )
    .unwrap()
}

fn array(name: &str, base: u64, len: u64, kind: ArrayKind) -> ArrayDef {
    ArrayDef {
        name: name.into(),
        base,
        elem_width: 4,
        len,
        kind,
    }
}

fn gemm_config(m: u32, n: u32, k: u32) -> AnalysisConfig {
    let mut config = AnalysisConfig::new((2, 2, 1));
    config.grid_dim = (n.div_ceil(2), m.div_ceil(2), 1);
    config.arrays = vec![
        array("A", 0x10000, u64::from(m * k), ArrayKind::Input),
        array("B", 0x20000, u64::from(k * n), ArrayKind::Input),
        array("C", 0x30000, u64::from(m * n), ArrayKind::Output),
    ];
    config.params = ["A", "B", "C"]
        .map(|n| ParamValue::ArrayPtr(n.into()))
        .to_vec();
    config
        .params
        .extend([m, n, k].map(|n| ParamValue::Int(i64::from(n))));
    config
}

fn gemm_spec(m: u32, n: u32, k: u32) -> Spec {
    spec(MATMUL, &[("M", m.into()), ("N", n.into()), ("K", k.into())])
}

fn run(source: &str, config: AnalysisConfig) -> GridVerification {
    verify_grid(&common::parse(source), None, config, 32).unwrap()
}

#[test]
fn grid_tiled_gemm_proves_every_output_including_tail_tiles() {
    for (m, n, k) in [(2, 2, 1), (4, 6, 4), (3, 5, 3)] {
        let config = gemm_config(m, n, k);
        let count = config.grid_dim.0 * config.grid_dim.1;
        let grid = run(GEMM, config);
        assert_eq!(grid.analysis().ctas.len(), count as usize);
        assert!(
            grid.graph_reports()
                .iter()
                .all(|g| g.conclusion() == GraphConclusion::Verified)
        );
        assert!(grid.conflict().is_none());
        grid.analysis().arena().validate().unwrap();
        let solved = grid
            .solve(&gemm_spec(m, n, k), &EquivCheckOptions::default())
            .unwrap();
        let total = u64::from(m * n);
        assert_eq!(
            solved.solution.verdict(),
            EquivalenceVerdict::Equivalent {
                checked: total,
                total
            }
        );
        assert_eq!(
            solved.decision.verdict,
            Verdict::Accept,
            "{:?}",
            solved.decision
        );
    }
}

#[test]
fn grid_refutes_wrong_values_only_in_nonzero_ctas() {
    let wrong = GEMM.replace(
        "st.global.f32 [%rd9], %f0;",
        "setp.ne.u32 %p6, %r2, 0;\n    @%p6 add.f32 %f0, %f0, 0f3F800000;\n    st.global.f32 [%rd9], %f0;",
    );
    let grid = run(&wrong, gemm_config(4, 6, 4));
    assert!(grid.conflict().is_none());
    let solved = grid
        .solve(&gemm_spec(4, 6, 4), &EquivCheckOptions::default())
        .unwrap();
    let EquivalenceVerdict::Refuted { elements } = solved.solution.verdict() else {
        panic!("{:?}", solved.solution);
    };
    assert!(!elements.is_empty());
    assert!(elements.iter().all(|(name, i)| name == "C" && i % 6 >= 2));
    assert_eq!(solved.decision.verdict, Verdict::Reject);
}

#[test]
fn grid_sampling_cannot_hide_unwritten_cta_outputs() {
    let missing = GEMM.replace(
        "st.global.f32 [%rd9], %f0;",
        "setp.eq.u32 %p6, %r2, 0;\n    @%p6 st.global.f32 [%rd9], %f0;",
    );
    let grid = run(&missing, gemm_config(4, 6, 4));
    let options = EquivCheckOptions {
        sample: 1,
        ..Default::default()
    };
    let solved = grid.solve(&gemm_spec(4, 6, 4), &options).unwrap();
    assert!(matches!(
        solved.solution.verdict(),
        EquivalenceVerdict::IndexSetMismatch { .. }
    ));
    assert_eq!(solved.decision.verdict, Verdict::Reject);
}

fn kernel(body: &str) -> String {
    format!(
        r#"
.version 8.6
.target sm_100a
.address_size 64
.visible .entry k(.param .u64 a, .param .u64 out) {{
    .reg .u32 %r<10>;
    .reg .u64 %rd<5>;
    .reg .pred %p<4>;
    .shared .align 8 .b64 mb;
    .shared .align 4 .b32 s;
    ld.param.u64 %rd0, [a];
    ld.param.u64 %rd1, [out];
    mov.u32 %r0, %ctaid.x;
    mul.wide.u32 %rd2, %r0, 4;
    add.u64 %rd3, %rd1, %rd2;
    setp.eq.u32 %p0, %r0, 0;
{body}
    st.global.u32 [%rd3], 0;
    ret;
}}
"#
    )
}

fn two_ctas() -> AnalysisConfig {
    let mut config = AnalysisConfig::new((1, 1, 1));
    config.grid_dim = (2, 1, 1);
    config.arrays = vec![
        array("a", 0x10000, 1, ArrayKind::Input),
        array("out", 0x20000, 2, ArrayKind::Output),
    ];
    config.params = ["a", "out"]
        .map(|n| ParamValue::ArrayPtr(n.into()))
        .to_vec();
    config
}

fn zeros() -> Spec {
    spec("dim N; array out[N]; out[i] = 0;", &[("N", 2)])
}

#[test]
fn grid_cross_cta_write_read_conflict_uses_byte_footprints_of_non_outputs() {
    let grid = run(
        &kernel("@%p0 st.global.u16 [%rd0+2], 7;\n    @!%p0 ld.global.u32 %r1, [%rd0];"),
        two_ctas(),
    );
    let conflict = grid.conflict().unwrap();
    assert_ne!(conflict.first.cta, conflict.second.cta);
    assert_eq!(conflict.first.memory.mode, AccessMode::Read);
    assert_eq!(conflict.second.memory.mode, AccessMode::Write);
    assert_eq!(
        conflict.overlap,
        Footprint::Bytes {
            addr: 0x10002,
            width: 2
        }
    );
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Reject
    );
}

#[test]
fn grid_rejects_equal_cross_cta_writes_even_outside_outputs() {
    let grid = run(&kernel("st.global.u32 [%rd0], 7;"), two_ctas());
    let conflict = grid.conflict().unwrap();
    assert_eq!(conflict.first.memory.mode, AccessMode::Write);
    assert_eq!(conflict.second.memory.mode, AccessMode::Write);
    assert_eq!(
        conflict.overlap,
        Footprint::Bytes {
            addr: 0x10000,
            width: 4
        }
    );
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Reject
    );
}

#[test]
fn grid_keeps_duplicate_output_writers_instead_of_choosing_a_winner() {
    let source = kernel("").replace("mul.wide.u32 %rd2, %r0, 4;", "mov.u64 %rd2, 0;");
    let grid = run(&source, two_ctas());
    assert!(matches!(
        grid.analysis().symbolic_outputs(),
        Err(GridOutputsUnavailable::Overlap {
            index: 0,
            first: CtaId((0, 0, 0)),
            second: CtaId((1, 0, 0)),
            ..
        })
    ));
    assert!(grid.conflict().is_some());
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Reject
    );
}

#[test]
fn grid_enumerates_all_three_cta_coordinates() {
    let source = kernel("")
        .replace(
            "mov.u32 %r0, %ctaid.x;",
            r#"
    mov.u32 %r0, %ctaid.x;
    mov.u32 %r1, %ctaid.y;
    mov.u32 %r2, %ctaid.z;
    mov.u32 %r3, %nctaid.x;
    mov.u32 %r4, %nctaid.y;
    mad.lo.u32 %r2, %r2, %r4, %r1;
    mad.lo.u32 %r0, %r2, %r3, %r0;
"#,
        )
        .replace("st.global.u32 [%rd3], 0;", "st.global.u32 [%rd3], %r0;");
    let mut config = two_ctas();
    config.grid_dim = (2, 2, 2);
    config.arrays[1].len = 8;
    let grid = run(&source, config);
    assert_eq!(
        grid.analysis()
            .ctas
            .iter()
            .map(|c| c.cta)
            .collect::<Vec<_>>(),
        vec![
            CtaId((0, 0, 0)),
            CtaId((1, 0, 0)),
            CtaId((0, 1, 0)),
            CtaId((1, 1, 0)),
            CtaId((0, 0, 1)),
            CtaId((1, 0, 1)),
            CtaId((0, 1, 1)),
            CtaId((1, 1, 1)),
        ]
    );
    let solved = grid
        .solve(
            &spec("dim N; array out[N]; out[i] = i;", &[("N", 8)]),
            &Default::default(),
        )
        .unwrap();
    assert_eq!(
        solved.solution.verdict(),
        EquivalenceVerdict::Equivalent {
            checked: 8,
            total: 8
        }
    );
    assert_eq!(solved.decision.verdict, Verdict::Accept);
}

#[test]
fn grid_cross_cta_async_copy_reads_also_conflict() {
    let source = kernel(
        r#"
    @!%p0 bra COPY;
    st.global.u32 [%rd0], 7;
    bra DONE;
COPY:
    mov.u32 %r1, s;
    cp.async.ca.shared.global [%r1], [%rd0], 4;
    cp.async.commit_group;
    cp.async.wait_group 0;
DONE:
"#,
    );
    let grid = run(&source, two_ctas());
    let conflict = grid.conflict().unwrap();
    assert!([conflict.first, conflict.second].iter().any(|access| {
        let cta = grid
            .analysis()
            .ctas
            .iter()
            .find(|cta| cta.cta == access.cta)
            .unwrap();
        matches!(cta.graph.event(access.event).ctx, ExecContext::Async(_))
    }));
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Reject
    );
}

#[test]
fn grid_does_not_reuse_a_previous_ctas_shared_memory() {
    let source =
        kernel("mov.u32 %r1, s;\n    @%p0 st.shared.u32 [%r1], 7;\n    ld.shared.u32 %r2, [%r1];")
            .replace("st.global.u32 [%rd3], 0;", "st.global.u32 [%rd3], %r2;");
    let grid = run(&source, two_ctas());
    assert!(matches!(
        grid.analysis().symbolic_outputs(),
        Err(GridOutputsUnavailable::Cta {
            cta: CtaId((1, 0, 0)),
            ..
        })
    ));
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Unknown
    );
}

#[test]
fn grid_errors_in_nonzero_ctas_cannot_inherit_cta_zero_verification() {
    let grid = run(&kernel("@!%p0 trap;"), two_ctas());
    assert_eq!(
        grid.graph_reports()[0].conclusion(),
        GraphConclusion::Verified
    );
    assert!(matches!(
        grid.analysis().ctas[1].graph.terminal(),
        Terminal::Aborted { .. }
    ));
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Unknown
    );
}

#[test]
fn grid_checks_deadlocks_in_each_ctas_own_mbarrier_state() {
    let source = kernel(
        r#"
    @%p0 bra DONE;
    mov.u32 %r1, mb;
    mbarrier.init.shared.b64 [%r1], 1;
WAIT:
    mbarrier.try_wait.parity.shared.b64 %p1, [%r1], 0;
    @!%p1 bra WAIT;
DONE:
"#,
    );
    let grid = run(&source, two_ctas());
    assert_eq!(
        grid.graph_reports()[0].conclusion(),
        GraphConclusion::Verified
    );
    assert!(matches!(
        grid.analysis().ctas[1].graph.terminal(),
        Terminal::Stuck { .. }
    ));
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Reject
    );
}

#[test]
fn grid_instruction_budget_is_shared_across_ctas() {
    let source = kernel("");
    let module = common::parse(&source);
    let mut config = two_ctas();
    let single = verify_kernel(&module, None, config.clone()).unwrap();
    config.max_instructions = single.analysis.stats.instructions;
    let grid = run(&source, config);
    assert_eq!(
        grid.graph_reports()[0].conclusion(),
        GraphConclusion::Verified
    );
    assert!(matches!(
        grid.analysis().symbolic_outputs(),
        Err(GridOutputsUnavailable::Cta {
            cta: CtaId((1, 0, 0)),
            reason: OutputsUnavailable::Aborted(EvalError::InstructionLimit { .. })
        })
    ));
    assert_eq!(
        grid.solve(&zeros(), &Default::default())
            .unwrap()
            .decision
            .verdict,
        Verdict::Unknown
    );
}

#[test]
fn grid_rejects_zero_overflowing_or_over_limit_launches() {
    let module = common::parse(&kernel(""));
    for dims in [
        (0, 1, 1),
        (1, 0, 1),
        (1, 1, 0),
        (33, 1, 1),
        (u32::MAX, u32::MAX, u32::MAX),
    ] {
        let mut config = two_ctas();
        config.grid_dim = dims;
        assert!(verify_grid(&module, None, config, 32).is_err());
    }
    let mut config = two_ctas();
    config.cta = (1, 0, 0);
    assert!(verify_grid(&module, None, config, 32).is_err());
    let mut config = two_ctas();
    config.block_dim = (u32::MAX, u32::MAX, 2);
    assert!(verify_grid(&module, None, config, 32).is_err());
    assert!(verify_grid(&module, None, two_ctas(), 0).is_err());
}
