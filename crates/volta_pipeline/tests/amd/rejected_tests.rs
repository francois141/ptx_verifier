//! AMD kernels the analysis must reject: invalid launches, unsupported instructions and
//! values it does not model, each with its expected lowering or execution error.

use crate::common;

use common::amd::{amd_fixture, array, array_of, check_amd_launch};
use volta_amd_analysis::OutputType::{F32, U32};
use volta_amd_analysis::frontend::parse::parse_kernel;
use volta_amd_analysis::{
    AnalysisError, AnalysisResult, ArrayKind, EvalError, InstrId, LdsLaneAccess, LdsRace, Terminal,
    WaveId, WorkgroupLaunch, analyze, analyze_grid,
};

#[test]
fn global_memory_unrepresentable_exclusive_ends_abort_before_graph_checks() {
    for kernel in [
        "load_word_end",
        "load_half_end",
        "load_tuple_end",
        "store_word_end",
        "store_half_end",
        "store_high_half_end",
        "store_tuple_end",
        "scalar_load_end",
        "scalar_tuple_end",
        "scalar_base_load_end",
    ] {
        let checked = common::amd::check_amd(
            "execution_error/global_address_end.s",
            amd_fixture!("execution_error/global_address_end"),
            kernel,
            1,
            &[],
            &[],
        );
        assert!(
            matches!(
                checked.analysis.terminal,
                Terminal::Aborted {
                    error: EvalError::AddressOverflow,
                    ..
                }
            ),
            "{kernel}: {:?}",
            checked.analysis.terminal
        );
        checked.analysis.graph.validate().unwrap();
        assert!(checked.analysis.graph.accesses().is_empty(), "{kernel}");
        assert!(
            matches!(
                checked.report.conclusion(),
                volta_graph_check::GraphConclusion::Unknown { .. }
            ),
            "{kernel}"
        );
    }
}

#[test]
fn global_memory_representable_high_addresses_reach_the_normal_memory_error() {
    let checked = common::amd::check_amd(
        "execution_error/global_address_end.s",
        amd_fixture!("execution_error/global_address_end"),
        "load_word_before_end",
        1,
        &[],
        &[],
    );
    assert!(
        matches!(checked.analysis.terminal,
            Terminal::Aborted { error: EvalError::GlobalRead { address }, .. }
            if address == u64::MAX - 7
        ),
        "{:?}",
        checked.analysis.terminal
    );
    checked.analysis.graph.validate().unwrap();
    assert_eq!(checked.analysis.graph.accesses().len(), 1);
    assert!(matches!(
        checked.report.conclusion(),
        volta_graph_check::GraphConclusion::Unknown { .. }
    ));
}

#[test]
fn global_memory_overlapping_lanes_are_rejected_before_schedule_selects_a_value() {
    for (kernel, element, input_len, address, lanes) in [
        (
            "lane_race",
            volta_amd_analysis::Element::Word,
            64,
            0x20000,
            [0..1, 32..33],
        ),
        (
            "buffer_lane_race",
            volta_amd_analysis::Element::Word,
            64,
            0x20000,
            [0..1, 32..33],
        ),
        (
            "short_lane_race",
            volta_amd_analysis::Element::Bf16,
            128,
            0x20000,
            [0..1, 32..33],
        ),
        (
            "buffer_short_lane_race",
            volta_amd_analysis::Element::Bf16,
            128,
            0x20000,
            [0..1, 32..33],
        ),
        (
            "high_half_lane_race",
            volta_amd_analysis::Element::Bf16,
            128,
            0x20000,
            [0..1, 32..33],
        ),
        (
            "overlapping_tuple",
            volta_amd_analysis::Element::Word,
            128,
            0x20004,
            [0..1, 1..2],
        ),
        (
            "different_log",
            volta_amd_analysis::Element::Word,
            64,
            0x20000,
            [0..1, 1..2],
        ),
        (
            "ordered_difference",
            volta_amd_analysis::Element::Word,
            64,
            0x20000,
            [0..32, 32..64],
        ),
        (
            "swapped_pair",
            volta_amd_analysis::Element::Bf16,
            128,
            0x20000,
            [0..32, 32..64],
        ),
    ] {
        let run = super::graph_tests::run_global_memory(kernel, 64, element, input_len, 128);
        assert!(
            matches!(run.analysis.terminal,
                Terminal::Aborted { error: EvalError::GlobalRace(race), .. }
                if race.address == address && race.wave == WaveId(0) && race.workgroup == 0
                    && lanes[0].contains(&race.lanes[0]) && lanes[1].contains(&race.lanes[1])
            ),
            "{kernel}: {:?}",
            run.analysis.terminal
        );
        assert!(run.analysis.symbolic_outputs.is_none(), "{kernel}");
        run.analysis.graph.validate().unwrap();
    }
}

// Test rejection of empty or overflowing grids and selected workgroups outside the grid.
#[test]
fn invalid_workgroup_launches_are_rejected() {
    let kernel = parse_kernel(include_str!("success/workgroup_ids.s"), "workgroup_xyz").unwrap();
    let out = array_of("out", 0x10000, 192, ArrayKind::Output(U32));
    for (grid_size, workgroup_id) in [
        ((0, 1, 1), (0, 0, 0)),
        ((1, 0, 1), (0, 0, 0)),
        ((1, 1, 0), (0, 0, 0)),
        ((3, 4, 6), (3, 0, 0)),
        ((3, 4, 6), (0, 4, 0)),
        ((3, 4, 6), (0, 0, 6)),
    ] {
        let launch = WorkgroupLaunch {
            kernarg_address: 0x1000,
            workgroup_size: (64, 1, 1),
            workgroup_id,
            grid_size,
            dynamic_lds_bytes: 0,
        };
        let result = analyze(
            &kernel,
            &launch,
            &out.base.to_le_bytes(),
            std::slice::from_ref(&out),
        );
        assert!(
            matches!(result, Err(AnalysisError::Eval(EvalError::Launch { .. }))),
            "expected launch rejection for grid {grid_size:?}, workgroup {workgroup_id:?}"
        );
    }
    for grid_size in [(0, 1, 1), (1, 0, 1), (1, 1, 0), (1 << 31, 1 << 31, 4)] {
        let launch = WorkgroupLaunch {
            kernarg_address: 0x1000,
            workgroup_size: (64, 1, 1),
            workgroup_id: (0, 0, 0),
            grid_size,
            dynamic_lds_bytes: 0,
        };
        let result = analyze_grid(
            &kernel,
            &launch,
            &out.base.to_le_bytes(),
            std::slice::from_ref(&out),
        );
        assert!(
            matches!(result, Err(AnalysisError::Eval(EvalError::Launch { .. }))),
            "expected launch rejection for grid {grid_size:?}"
        );
    }
}
// Test that individually valid workgroups cannot share one LDS graph when their addresses differ.
#[test]
fn grid_runs_reject_different_lds_addresses() {
    let kernel = parse_kernel(
        include_str!("success/workgroup_ids.s"),
        "grid_lds_addresses",
    )
    .unwrap();
    let launch = WorkgroupLaunch {
        kernarg_address: 0x1000,
        workgroup_size: (64, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (2, 1, 1),
        dynamic_lds_bytes: 0,
    };
    let out = array_of("out", 0x10000, 128, ArrayKind::Output(U32));
    let arrays = std::slice::from_ref(&out);
    let kernarg = out.base.to_le_bytes();
    for group in 0..2 {
        let selected = WorkgroupLaunch {
            workgroup_id: (group, 0, 0),
            ..launch
        };
        let alone = analyze(&kernel, &selected, &kernarg, arrays).unwrap();
        assert_eq!(alone.terminal, Terminal::Completed);
    }
    let grid = analyze_grid(&kernel, &launch, &kernarg, arrays).unwrap();
    assert!(matches!(
        grid.terminal,
        Terminal::Aborted {
            error: EvalError::DependsOnWorkgroup,
            ..
        }
    ));
    assert!(grid.workgroups.is_empty());
}
// Test that each workgroup alone runs with its own EXEC, and that a grid run is rejected when
// its workgroups leave different lanes active.
#[test]
fn grid_runs_reject_different_active_lanes() {
    let source = amd_fixture!("success/exec_ops");
    let kernel = parse_kernel(source, "workgroup_exec").unwrap();
    let launch = WorkgroupLaunch {
        kernarg_address: 0x1000,
        workgroup_size: (64, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (2, 1, 1),
        dynamic_lds_bytes: 0,
    };
    let out = array("out", 0x10000, ArrayKind::Output(U32));
    let arrays = std::slice::from_ref(&out);
    let kernarg = out.base.to_le_bytes();
    // Workgroup 0 runs the second move in no lane, and workgroup 1 runs it in every lane. Each
    // run's outputs are read once its graph verifies.
    for (group, word) in [(0, 7), (1, 9)] {
        let selected = WorkgroupLaunch {
            workgroup_id: (group, 0, 0),
            ..launch
        };
        let file = "success/exec_ops.s";
        let alone = check_amd_launch(file, source, "workgroup_exec", &selected, &kernarg, arrays);
        let outputs = alone.verified_outputs();
        for lane in 0..64 {
            let stored = outputs
                .element("out", lane)
                .and_then(|id| outputs.arena.as_int_const(id));
            assert_eq!(stored, Some(word), "workgroup {group}, out[{lane}]");
        }
    }
    let grid = analyze_grid(&kernel, &launch, &kernarg, arrays).unwrap();
    assert!(matches!(
        grid.terminal,
        Terminal::Aborted {
            error: EvalError::DependsOnWorkgroup,
            ..
        }
    ));
    assert!(grid.workgroups.is_empty());
}
// Test that a later workgroup's NaN source is rejected before multiplication by zero can fold.
#[test]
fn grid_runs_do_not_hide_nan_sources_in_later_workgroups() {
    let kernel = parse_kernel(include_str!("success/workgroup_ids.s"), "grid_lds_nan").unwrap();
    let launch = WorkgroupLaunch {
        kernarg_address: 0x1000,
        workgroup_size: (64, 1, 1),
        workgroup_id: (0, 0, 0),
        grid_size: (2, 1, 1),
        dynamic_lds_bytes: 0,
    };
    let out = array_of("out", 0x10000, 128, ArrayKind::Output(F32));
    let arrays = std::slice::from_ref(&out);
    let kernarg = out.base.to_le_bytes();
    let first = analyze(&kernel, &launch, &kernarg, arrays).unwrap();
    assert_eq!(first.terminal, Terminal::Completed);
    let second = analyze(
        &kernel,
        &WorkgroupLaunch {
            workgroup_id: (1, 0, 0),
            ..launch
        },
        &kernarg,
        arrays,
    )
    .unwrap();
    assert!(matches!(
        second.terminal,
        Terminal::Aborted {
            error: EvalError::InvalidFloatVgpr { .. },
            ..
        }
    ));
    let grid = analyze_grid(&kernel, &launch, &kernarg, arrays).unwrap();
    assert!(matches!(
        grid.terminal,
        Terminal::Aborted {
            error: EvalError::InvalidFloatVgpr { .. },
            ..
        }
    ));
    assert!(grid.workgroups.is_empty());
}
// Test that a register pair is not an f64 once a half is read as a word or overwritten, or when
// it holds two symbolic words, and that a constant encoding a NaN is rejected.
#[test]
fn invalid_f64_sources_are_rejected() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(F32)),
    ];
    type ErrorCheck = fn(&EvalError) -> bool;
    let cases: [(&str, ErrorCheck); 4] = [
        ("f64_half_as_word", |error| {
            matches!(error, EvalError::F64Half { .. })
        }),
        ("f64_overwritten_half", |error| {
            matches!(error, EvalError::F64Half { .. })
        }),
        ("f64_from_symbolic_words", |error| {
            matches!(error, EvalError::InvalidF64Vgpr { .. })
        }),
        ("f64_nan_constant", |error| {
            matches!(error, EvalError::InvalidF64Bits(_))
        }),
    ];
    for (kernel, expected) in cases {
        common::amd::check_rejected_kernel(
            "execution_error/unsupported",
            kernel,
            &arrays,
            |result| {
                matches!(
                    result,
                    Ok(AnalysisResult {
                        terminal: Terminal::Aborted { error, .. },
                        symbolic_outputs: None,
                        ..
                    }) if expected(error)
                )
            },
        );
    }
}
// Test that a symbolic input cannot be exported as a concrete integer word.
#[test]
fn symbolic_integer_outputs_are_rejected() {
    let arrays = [
        array("in", 0x10000, ArrayKind::Input),
        array("out", 0x20000, ArrayKind::Output(U32)),
    ];
    common::amd::check_rejected_kernel("success/copy", "copy", &arrays, |result| {
        matches!(
            result,
            Ok(AnalysisResult {
                terminal: Terminal::Aborted {
                    error: EvalError::InvalidIntegerOutput { address: 0x20000 },
                    ..
                },
                symbolic_outputs: None,
                ..
            })
        )
    });
}
// Test that storing a NaN bit pattern to a float output aborts instead of exporting a real value.
#[test]
fn nan_float_outputs_are_rejected() {
    let arrays = [array("out", 0x10000, ArrayKind::Output(F32))];
    common::amd::check_rejected_kernel(
        "success/output_constants",
        "nan_output",
        &arrays,
        |result| {
            matches!(
                result,
                Ok(AnalysisResult {
                    terminal: Terminal::Aborted {
                        error: EvalError::InvalidFloatOutput { address: 0x10000 },
                        ..
                    },
                    symbolic_outputs: None,
                    ..
                })
            )
        },
    );
}
// Test that integer arithmetic and bitwise operations reject symbolic inputs,
// because symbolic values are floats without known bits. `symbolic_negation`'s
// sign-bit XOR is not among them: it is exactly `-x`.
#[test]
fn integer_operations_on_symbolic_values_are_rejected() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(F32)),
    ];
    for kernel in ["symbolic_shift", "symbolic_add", "symbolic_not"] {
        common::amd::check_rejected_kernel(
            "execution_error/unsupported",
            kernel,
            &arrays,
            |result| {
                matches!(
                    result,
                    Ok(AnalysisResult {
                        terminal: Terminal::Aborted {
                            error: EvalError::SymbolicWord { lane: 0 },
                            ..
                        },
                        symbolic_outputs: None,
                        ..
                    })
                )
            },
        );
    }
}
// Test that a scalar AND rejects the symbolic lane mask produced by a float comparison.
#[test]
fn scalar_operations_on_symbolic_masks_are_rejected() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(U32)),
    ];
    common::amd::check_rejected_kernel(
        "execution_error/unsupported",
        "symbolic_mask",
        &arrays,
        |result| {
            matches!(
                result,
                Ok(AnalysisResult {
                    terminal: Terminal::Aborted {
                        error: EvalError::SymbolicSgpr(_),
                        ..
                    },
                    symbolic_outputs: None,
                    ..
                })
            )
        },
    );
}
// Test that a store executed only where the input is positive is rejected: after the compiled
// `s_and_saveexec_b64`, EXEC is a symbolic predicate per lane, which guards register writes only.
#[test]
fn data_dependent_divergence_is_rejected() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(F32)),
    ];
    common::amd::check_rejected_kernel(
        "execution_error/unsupported",
        "divergent_store",
        &arrays,
        |result| {
            matches!(
                result,
                Ok(AnalysisResult {
                    terminal: Terminal::Aborted {
                        error: EvalError::UnderLanePredicate {
                            instruction: "global_store"
                        },
                        ..
                    },
                    symbolic_outputs: None,
                    ..
                })
            )
        },
    );
}
// Test that a register stays pending in the odd lanes, whose global load is in flight, when a
// wait completes the even lanes' LDS read into it: reading it in lane 1 is rejected.
#[test]
fn a_load_stays_pending_in_lanes_that_skipped_a_completed_read() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(F32)),
    ];
    common::amd::check_rejected_kernel(
        "success/exec_ops",
        "pending_in_other_lanes",
        &arrays,
        |result| {
            matches!(
                result,
                Ok(AnalysisResult {
                    terminal: Terminal::Aborted {
                        error: EvalError::PendingVgpr { lane: 1, .. },
                        ..
                    },
                    symbolic_outputs: None,
                    ..
                })
            )
        },
    );
}
// Test that lanes 0 and 32 writing word 0 in one ds_write_b32 (instruction 7) is rejected.
#[test]
fn two_lds_writes_in_the_same_wave_are_rejected() {
    let arrays = [
        array("input", 0x10000, ArrayKind::Input),
        array("output", 0x20000, ArrayKind::Output(F32)),
    ];
    let ds_write_lane = |lane| LdsLaneAccess {
        wave: WaveId(0),
        lane,
        pc: InstrId(7),
    };
    let expected = Terminal::Aborted {
        wave: WaveId(0),
        pc: InstrId(7),
        error: EvalError::LdsRace(LdsRace {
            address: 0,
            earlier: ds_write_lane(0),
            later: ds_write_lane(32),
        }),
    };
    common::amd::check_rejected_kernel(
        "execution_error/lds_race",
        "write_write_race",
        &arrays,
        |result| result.as_ref().is_ok_and(|run| run.terminal == expected),
    );
}
