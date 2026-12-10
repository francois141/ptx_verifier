//! AMD kernels' event graphs through the graph branch. Each wave is a graph thread; each DS
//! instruction is an async operation that branches off its wave at issue and joins it at the
//! `s_waitcnt lgkmcnt` that completes it; each `s_barrier` gathers the waves into a generation
//! and scatters them from it. Race-free kernels must conclude `Verified`, and racy ones must fail
//! the memory-conflict check with the expected pair of waves.

use crate::common;

use std::collections::BTreeSet;

use volta_amd_analysis::ArrayKind::{Input, Output};
use volta_amd_analysis::OutputType::{F32, U32};
use volta_amd_analysis::{ArrayDef, ArrayKind, Element};
use volta_graph::AccessMode::{Read, Write};
use volta_graph::{AsyncOpKind, EventKind, Footprint, GenerationKind, Space};
use volta_graph_check::races::conflict::ConflictKind;
use volta_graph_check::{GraphConclusion, PropertyResult};

use common::Side;
use common::amd::{
    AmdChecked, CK_FMHA_KERNEL, CK_GEMM_KERNEL, CK_GEMM_MAIN_LOOP_KERNEL, CK_RMSNORM_KERNEL,
    FMHA_K_BASE, FMHA_Q_BASE, GEMM_A_BASE, GEMM_B_BASE, GEMM_C_BASE, amd_fixture, check_amd,
    ck_fixture, ck_fmha_kernarg, ck_gemm_kernarg, ck_rmsnorm_kernarg, fmha_arrays, gemm_arrays,
    rmsnorm_arrays,
};

pub(super) fn run_global_memory(
    kernel: &str,
    workitems: u32,
    element: Element,
    input_len: u64,
    output_len: u64,
) -> AmdChecked {
    let arrays = [
        ArrayDef {
            name: "a".into(),
            base: 0x10000,
            len: input_len,
            kind: Input,
            element,
        },
        ArrayDef {
            name: "out".into(),
            base: 0x20000,
            len: output_len,
            kind: Output(F32),
            element,
        },
    ];
    let kernarg: Vec<u8> = arrays
        .iter()
        .flat_map(|array| array.base.to_le_bytes())
        .collect();
    check_amd(
        "check_failure/global_memory.s",
        amd_fixture!("check_failure/global_memory"),
        kernel,
        workitems,
        &kernarg,
        &arrays,
    )
}

#[test]
fn global_memory_cross_wave_stores_race_for_global_buffer_and_half_words() {
    for (kernel, element, input_len) in [
        ("ww_race", Element::Word, 128),
        ("same_log", Element::Word, 128),
        ("buffer_ww_race", Element::Word, 128),
        ("short_ww_race", Element::Bf16, 128),
        ("buffer_short_ww_race", Element::Bf16, 128),
    ] {
        let run = run_global_memory(kernel, 128, element, input_len, 64);
        assert_eq!(
            run.analysis.terminal,
            volta_amd_analysis::Terminal::Completed,
            "{kernel}"
        );
        run.analysis.graph.validate().unwrap();
        let conflicts = run.report.conflicts.violations();
        assert!(
            conflicts.iter().any(|race| {
                race.kind == ConflictKind::WriteWrite
                    && race.location.space() == Space::Global
                    && common::side(&run.analysis.graph, race.earlier).thread == 0
                    && common::side(&run.analysis.graph, race.later).thread == 1
            }),
            "{kernel}: {conflicts:?}"
        );
        assert!(
            matches!(run.report.conclusion(), GraphConclusion::Rejected { .. }),
            "{kernel}"
        );
    }
}

#[test]
fn global_memory_disjoint_words_and_adjacent_halves_verify() {
    for (kernel, element) in [
        ("disjoint", Element::Word),
        ("disjoint_halves", Element::Bf16),
    ] {
        let run = run_global_memory(kernel, 128, element, 128, 128);
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{kernel}"
        );
        assert!(
            !run.analysis
                .graph
                .provenance()
                .assumptions
                .contains(&volta_graph::Assumption::SharedMemoryOnly)
        );
        let accesses: Vec<_> = run
            .analysis
            .graph
            .accesses()
            .values()
            .filter(|access| access.space == Space::Global)
            .collect();
        assert_eq!(
            accesses.iter().filter(|access| access.mode == Read).count(),
            128
        );
        assert_eq!(
            accesses
                .iter()
                .filter(|access| access.mode == Write)
                .count(),
            128
        );
        let expected_width = match element {
            Element::Word => 4,
            Element::Bf16 => 2,
        };
        assert!(accesses.iter().all(|access| matches!(access.footprint, Footprint::Bytes { width, .. } if width == expected_width)));
        assert_eq!(run.verified_outputs().outputs[0].1.len(), 128);
    }
}

#[test]
fn global_memory_barrier_needs_the_wait_that_completes_its_accesses() {
    for kernel in [
        "barrier_without_vm_wait",
        "scalar_without_vm_wait",
        "lds_source_without_vm_wait",
    ] {
        let run = run_global_memory(kernel, 128, Element::Word, 128, 128);
        assert_eq!(
            run.analysis.terminal,
            volta_amd_analysis::Terminal::Completed,
            "{kernel}"
        );
        assert!(
            run.report.conflicts.violations().iter().any(|race| {
                race.kind == ConflictKind::WriteRead && race.location.space() == Space::Global
            }),
            "{kernel}: {:?}",
            run.report.conflicts
        );
        assert!(
            matches!(run.report.conclusion(), GraphConclusion::Rejected { .. }),
            "{kernel}"
        );
    }
    for kernel in [
        "wait_and_barrier",
        "scalar_wait_and_barrier",
        "lds_source_wait_and_barrier",
    ] {
        let run = run_global_memory(kernel, 128, Element::Word, 128, 128);
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{kernel}: {:?}",
            run.report.conflicts
        );
    }
}

#[test]
fn global_memory_sources_include_scalar_and_buffer_to_lds_reads() {
    for (kernel, kind, expected) in [
        ("scalar_wait_and_barrier", AsyncOpKind::ScalarMemory, 2),
        ("lds_source_wait_and_barrier", AsyncOpKind::LdsLoad, 128),
    ] {
        let run = run_global_memory(kernel, 128, Element::Word, 128, 128);
        let graph = &run.analysis.graph;
        let reads = graph.events().iter().filter(|(event, item)| {
            matches!(item.kind, EventKind::Access(access) if graph.access(access).space == Space::Global)
                && common::side(graph, *event) == Side::effect(common::side(graph, *event).thread, Read, kind)
        }).count();
        assert_eq!(reads, expected, "{kernel}");
    }
}

#[test]
fn global_memory_outside_buffer_and_inactive_lanes_have_no_effect() {
    let outside = run_global_memory("outside_buffer", 64, Element::Word, 64, 64);
    assert_eq!(outside.report.conclusion(), GraphConclusion::Verified);
    assert!(
        outside
            .analysis
            .graph
            .accesses()
            .values()
            .all(|access| access.space != Space::Global)
    );
    let inactive = run_global_memory("inactive_lanes", 64, Element::Word, 64, 1);
    assert_eq!(inactive.report.conclusion(), GraphConclusion::Verified);
    assert_eq!(
        inactive
            .analysis
            .graph
            .accesses()
            .values()
            .filter(|access| access.space == Space::Global)
            .count(),
        2
    );
    assert_eq!(inactive.verified_outputs().outputs[0].1.len(), 1);
}

#[test]
fn global_memory_same_wave_vmem_returns_in_issue_order() {
    for kernel in ["same_wave_reuse", "same_wave_buffer_lds"] {
        let run = run_global_memory(kernel, 64, Element::Word, 64, 64);
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{kernel}: {:?}",
            run.report.conflicts
        );
        assert_eq!(run.verified_outputs().outputs[0].1.len(), 64);
    }
    let scalar = run_global_memory("scalar_without_vm_wait", 64, Element::Word, 64, 64);
    assert!(matches!(
        scalar.report.conclusion(),
        GraphConclusion::Rejected { .. }
    ));
    assert!(
        scalar
            .report
            .conflicts
            .violations()
            .iter()
            .any(|race| race.kind == ConflictKind::WriteRead
                && race.location.space() == Space::Global)
    );
}

#[test]
fn global_memory_duplicate_stores_compare_the_selected_half_only() {
    let run = run_global_memory("same_high_half", 64, Element::Bf16, 128, 2);
    assert_eq!(
        run.report.conclusion(),
        GraphConclusion::Verified,
        "{:?}",
        run.analysis.terminal
    );
    assert_eq!(run.verified_outputs().outputs[0].1.len(), 1);
}

#[test]
fn global_memory_duplicate_stores_prove_separately_built_and_deep_expressions() {
    for kernel in ["same_log", "deep_commuted"] {
        let run = run_global_memory(kernel, 64, Element::Word, 64, 1);
        assert_eq!(
            run.analysis.terminal,
            volta_amd_analysis::Terminal::Completed
        );
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{kernel}: {:?}",
            run.analysis.terminal
        );
        assert_eq!(run.verified_outputs().outputs[0].1.len(), 1);
    }
}

#[test]
fn global_memory_duplicate_pairs_and_selected_halves_prove_their_actual_components() {
    use volta_expr::symbolic_full::{ExprArena, Type, Width};

    let run = run_global_memory("same_pair_and_selected_halves", 64, Element::Bf16, 128, 4);
    assert_eq!(
        run.report.conclusion(),
        GraphConclusion::Verified,
        "{:?}",
        run.analysis.terminal
    );
    let graph = &run.analysis.graph;
    for (addr, width) in [(0x20000, 4), (0x20004, 2), (0x20006, 2)] {
        assert!(graph.accesses().values().any(|access| {
            access.space == Space::Global
                && access.mode == Write
                && access.footprint == Footprint::Bytes { addr, width }
        }));
    }
    let mut arena = ExprArena::new();
    let input = arena.intern_string("a");
    let low = arena.input_element(input, 0);
    let high = arena.input_element(input, 1);
    let low = arena.log2(Type::Float(Width(32)), low);
    let high = arena.log2(Type::Float(Width(32)), high);
    let expected = volta_expr::FullOutputs {
        arena,
        outputs: vec![("out".into(), vec![(0, low), (1, high), (2, high), (3, low)])],
    }
    .lower()
    .unwrap();
    let actual = run.verified_outputs();
    assert_eq!(actual.outputs[0].1.len(), 4);
    for index in 0..4 {
        assert!(
            volta_equivalence::equiv::check_equivalent(
                &actual.arena,
                actual.element("out", index).unwrap(),
                &expected.arena,
                expected.element("out", index).unwrap(),
            )
            .unwrap(),
            "output {index}"
        );
    }
}

/// Two waves over 128-word `input` and `output` arrays, the kernel's two pointer arguments.
fn run_lds_sync(kernel: &str) -> AmdChecked {
    let arrays = [("input", 0x10000, Input), ("output", 0x20000, Output(F32))].map(
        |(name, base, kind): (&str, u64, ArrayKind)| ArrayDef {
            name: name.into(),
            base,
            len: 128,
            kind,
            element: Element::Word,
        },
    );
    let kernarg: Vec<u8> = arrays.iter().flat_map(|a| a.base.to_le_bytes()).collect();
    check_amd(
        "success/lds_sync.s",
        amd_fixture!("success/lds_sync"),
        kernel,
        128,
        &kernarg,
        &arrays,
    )
}

/// A wave's DS access.
fn ds(wave: u32, mode: volta_graph::AccessMode) -> Side {
    Side::effect(wave, mode, AsyncOpKind::Ds)
}

// Test that LDS exchanges verify when waits complete the accesses before each barrier.
#[test]
fn lds_accesses_ordered_by_waits_and_barriers_are_verified() {
    for kernel in ["exchange", "two_rounds"] {
        let run = run_lds_sync(kernel);
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{kernel}"
        );
        assert!(run.analysis.symbolic_outputs.is_some(), "{kernel}");
    }
}

// Test that a read of another wave's word races its write when no barrier orders them, when the
// barrier comes before the s_waitcnt that completes the write, and when a wave overwrites a word
// before the barrier that would keep the other wave's read ahead of it.
#[test]
fn lds_accesses_no_wait_and_barrier_order_race() {
    for (kernel, earlier, later) in [
        ("no_barrier", ds(0, Write), ds(1, Read)),
        ("barrier_without_wait", ds(1, Write), ds(0, Read)),
        ("overwrite_without_barrier", ds(0, Write), ds(1, Read)),
    ] {
        let run = run_lds_sync(kernel);
        let graph = &run.analysis.graph;
        let pairs = run.report.conflicts.violations();
        assert!(
            pairs.iter().any(|c| c.kind == ConflictKind::WriteRead
                && c.location.space() == Space::Shared
                && common::side(graph, c.earlier) == earlier
                && common::side(graph, c.later) == later),
            "{kernel}: expected an LDS write of {earlier:?} racing a read of {later:?}, got \
             {:?}",
            run.report.conflicts
        );
        assert!(
            pairs
                .iter()
                .all(|c| common::side(graph, c.earlier).thread
                    != common::side(graph, c.later).thread),
            "{kernel}: a wave's DS instructions run in issue order, got {pairs:?}"
        );
        assert!(
            matches!(run.report.conclusion(), GraphConclusion::Rejected { .. }),
            "{kernel}"
        );
    }
}

/// Run either CK GEMM specialization with the same array layout and kernel argument builder.
fn run_ck_gemm(kernel: &str, dims: [i32; 3]) -> AmdChecked {
    let arrays = gemm_arrays(dims.map(|d| d as u64));
    check_amd(
        "ck_gemm.s",
        ck_fixture!("ck_gemm"),
        kernel,
        128,
        &ck_gemm_kernarg(GEMM_A_BASE, GEMM_B_BASE, GEMM_C_BASE, dims),
        &arrays,
    )
}

// Test that three K tiles reuse the same LDS storage as one tile, with more accesses and
// four extra barrier generations, and that both executions verify.
#[test]
fn ck_gemm_main_loop_lds_accesses_are_ordered() {
    let no_loop = run_ck_gemm(CK_GEMM_KERNEL, [40, 40, 64]);
    let main_loop = run_ck_gemm(CK_GEMM_MAIN_LOOP_KERNEL, [40, 40, 192]);
    for run in [&no_loop, &main_loop] {
        assert_eq!(run.report.conclusion(), GraphConclusion::Verified);
    }

    // Repeated tiles add LDS accesses while still writing the same 32 KiB of LDS.
    let (PropertyResult::Pass(no_loop_memory), PropertyResult::Pass(main_loop_memory)) =
        (&no_loop.report.conflicts, &main_loop.report.conflicts)
    else {
        panic!("both CK GEMM memory-conflict checks must pass");
    };
    let lds_written = |run: &AmdChecked| {
        let graph = &run.analysis.graph;
        let bytes: BTreeSet<u64> = graph
            .accesses()
            .values()
            .filter(|a| a.space == Space::Shared && a.mode == Write)
            .flat_map(|a| match a.footprint {
                Footprint::Bytes { addr, width } => addr..addr + u64::from(width),
                Footprint::Tensor { .. } => 0..0,
            })
            .collect();
        bytes.len()
    };
    assert!(no_loop_memory.effects > 0);
    assert_eq!(lds_written(&no_loop), 32 * 1024);
    assert_eq!(lds_written(&main_loop), lds_written(&no_loop));
    assert!(main_loop_memory.effects > no_loop_memory.effects);

    // Each of the two main-loop iterations adds two workgroup barriers.
    let barrier_count = |run: &AmdChecked| {
        run.analysis
            .graph
            .generations()
            .values()
            .filter(|generation| matches!(generation.kind, GenerationKind::Barrier { .. }))
            .count()
    };
    assert_eq!(barrier_count(&main_loop), barrier_count(&no_loop) + 4);
}

// Test that the main loop's LDS accesses also verify with a partial fourth K tile (K = 200)
// and with 64 x 64 tiles that need no padding.
#[test]
fn ck_gemm_main_loop_lds_accesses_verify_at_other_sizes() {
    for dims in [[40, 40, 200], [64, 64, 256]] {
        let run = run_ck_gemm(CK_GEMM_MAIN_LOOP_KERNEL, dims);
        assert_eq!(
            run.report.conclusion(),
            GraphConclusion::Verified,
            "{dims:?}"
        );
    }
}

// Test that CK attention's four waves all write and read LDS, and that the execution verifies,
// so every conflicting pair of those accesses is ordered by waits and barriers.
#[test]
fn ck_fmha_lds_accesses_from_all_waves_are_ordered() {
    let run = check_amd(
        "ck_fmha.s",
        ck_fixture!("ck_fmha"),
        CK_FMHA_KERNEL,
        256,
        &ck_fmha_kernarg(FMHA_Q_BASE, FMHA_K_BASE, 1),
        &fmha_arrays(4096),
    );
    assert_eq!(run.report.conclusion(), GraphConclusion::Verified);

    // Collect the waves whose DS effects write and read LDS, so a verdict without
    // cross-wave LDS traffic cannot pass.
    let graph = &run.analysis.graph;
    let mut writers = BTreeSet::new();
    let mut readers = BTreeSet::new();
    for (event, ev) in graph.events().iter() {
        if let EventKind::Access(access) = ev.kind
            && graph.access(access).space == Space::Shared
        {
            let side = common::side(graph, event);
            match side.mode {
                Write => writers.insert(side.thread),
                Read => readers.insert(side.thread),
            };
        }
    }
    let waves = BTreeSet::from([0, 1, 2, 3]);
    assert_eq!((writers, readers), (waves.clone(), waves));
}

// Test that CK RMSNorm's four waves share their sums of squares through LDS and that the
// execution verifies. Only lane 0 of each wave stores its wave's sum, so the graph must hold
// exactly four LDS writes, one per wave, and reads from every wave.
#[test]
fn ck_rmsnorm_lds_accesses_from_all_waves_are_ordered() {
    let run = check_amd(
        "ck_rmsnorm2d.s",
        ck_fixture!("ck_rmsnorm2d"),
        CK_RMSNORM_KERNEL,
        256,
        &ck_rmsnorm_kernarg(1, 1024, 1.0 / 1_048_576.0),
        &rmsnorm_arrays(1, 1024),
    );
    assert_eq!(run.report.conclusion(), GraphConclusion::Verified);

    // Collect the waves whose DS effects write and read LDS, and count the written words.
    let graph = &run.analysis.graph;
    let mut writers = Vec::new();
    let mut readers = BTreeSet::new();
    for (event, ev) in graph.events().iter() {
        if let EventKind::Access(access) = ev.kind
            && graph.access(access).space == Space::Shared
        {
            let side = common::side(graph, event);
            match side.mode {
                Write => writers.push(side.thread),
                Read => {
                    readers.insert(side.thread);
                }
            }
        }
    }
    writers.sort();
    assert_eq!(writers, [0, 1, 2, 3]);
    assert_eq!(readers, BTreeSet::from([0, 1, 2, 3]));
}

// Test that a barrier alone leaves an LDS read racing another wave's overwrite, while a
// wait before that barrier orders the read and makes the same exchange verify.
#[test]
fn lds_reads_must_complete_before_the_reuse_barrier() {
    let waited = run_lds_sync("read_wait_before_reuse_barrier");
    assert_eq!(waited.report.conclusion(), GraphConclusion::Verified);

    let run = run_lds_sync("read_pending_across_reuse_barrier");
    assert!(run.analysis.symbolic_outputs.is_some());
    assert!(matches!(
        run.report.conclusion(),
        GraphConclusion::Rejected { .. }
    ));
    let graph = &run.analysis.graph;
    assert!(
        run.report.conflicts.violations().iter().any(|conflict| {
            conflict.kind == ConflictKind::ReadWrite
                && conflict.location.space() == Space::Shared
                && common::side(graph, conflict.earlier) == ds(0, Read)
                && common::side(graph, conflict.later) == ds(1, Write)
        }),
        "expected wave 0's pending LDS read to race wave 1's overwrite: {:?}",
        run.report.conflicts
    );
}

// Test that a completed kernel with an LDS race cannot supply snapshot outputs. The helper
// must reject its graph before reading or blessing an expected-output file.
#[test]
#[should_panic(expected = "the graph check did not verify the kernel: Rejected")]
fn snapshots_reject_completed_kernels_with_lds_races() {
    let arrays = [
        common::amd::array_of("input", 0x10000, 128, Input),
        common::amd::array_of("output", 0x20000, 128, Output(F32)),
    ];
    let kernarg: Vec<u8> = arrays.iter().flat_map(|a| a.base.to_le_bytes()).collect();
    common::amd::check_run_kernel(
        "success/lds_sync",
        "read_pending_across_reuse_barrier",
        128,
        &kernarg,
        &arrays,
    );
}

// Test that only the active lanes' LDS accesses enter the graph. `exec_ops` writes a word from
// every lane, from each odd lane and from lane 5 alone, and reads one from every lane twice and
// from each odd lane. The graph must hold exactly those accesses and verify.
#[test]
fn only_active_lanes_access_lds() {
    let arrays = [
        ("input", 0x10000, 64, Input),
        ("out", 0x20000, 64 * 32, Output(U32)),
        ("floats", 0x30000, 64, Output(F32)),
    ]
    .map(
        |(name, base, len, kind): (&str, u64, u64, ArrayKind)| ArrayDef {
            name: name.into(),
            base,
            len,
            kind,
            element: Element::Word,
        },
    );
    let kernarg: Vec<u8> = arrays.iter().flat_map(|a| a.base.to_le_bytes()).collect();
    let source = amd_fixture!("success/exec_ops");
    let run = check_amd(
        "success/exec_ops.s",
        source,
        "exec_ops",
        64,
        &kernarg,
        &arrays,
    );
    assert_eq!(run.report.conclusion(), GraphConclusion::Verified);

    // Count the LDS words written and read across the wave's DS instructions.
    let graph = &run.analysis.graph;
    let (mut writes, mut reads) = (0, 0);
    for (event, ev) in graph.events().iter() {
        if let EventKind::Access(access) = ev.kind
            && graph.access(access).space == Space::Shared
        {
            match common::side(graph, event).mode {
                Write => writes += 1,
                Read => reads += 1,
            }
        }
    }
    assert_eq!((writes, reads), (64 + 32 + 1, 64 + 64 + 32));
}
