	.amdgcn_target "amdgcn-amd-amdhsa--gfx950:xnack-"
	.text
	.globl same_wave_buffer_lds
	.type same_wave_buffer_lds,@function
same_wave_buffer_lds:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s6, 256
	s_mov_b32 s7, 0
	s_mov_b32 m0, 0
	buffer_load_dword v2, s[4:7], 0 offen lds
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_same_wave_buffer_lds:
	.size same_wave_buffer_lds, .Lfunc_end_same_wave_buffer_lds-same_wave_buffer_lds
	.amdhsa_kernel same_wave_buffer_lds
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl ww_race
	.type ww_race,@function
ww_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 63, v0
	v_lshlrev_b32_e32 v3, 2, v3
	global_store_dword v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_ww_race:
	.size ww_race, .Lfunc_end_ww_race-ww_race
	.amdhsa_kernel ww_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl lane_race
	.type lane_race,@function
lane_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 31, v0
	v_lshlrev_b32_e32 v3, 2, v3
	global_store_dword v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_lane_race:
	.size lane_race, .Lfunc_end_lane_race-lane_race
	.amdhsa_kernel lane_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl disjoint
	.type disjoint,@function
disjoint:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_endpgm
.Lfunc_end_disjoint:
	.size disjoint, .Lfunc_end_disjoint-disjoint
	.amdhsa_kernel disjoint
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl overlapping_tuple
	.type overlapping_tuple,@function
overlapping_tuple:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 3, v0
	global_load_dwordx2 v[4:5], v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_lshlrev_b32_e32 v3, 2, v0
	global_store_dwordx2 v3, v[4:5], s[2:3]
	s_endpgm
.Lfunc_end_overlapping_tuple:
	.size overlapping_tuple, .Lfunc_end_overlapping_tuple-overlapping_tuple
	.amdhsa_kernel overlapping_tuple
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl inactive_lanes
	.type inactive_lanes,@function
inactive_lanes:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 exec, 1
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_mov_b32_e32 v3, 0
	global_store_dword v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_inactive_lanes:
	.size inactive_lanes, .Lfunc_end_inactive_lanes-inactive_lanes
	.amdhsa_kernel inactive_lanes
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl buffer_ww_race
	.type buffer_ww_race,@function
buffer_ww_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s2, 512
	s_mov_b32 s3, 0
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_lshlrev_b32_e32 v2, 2, v0
	buffer_load_dword v1, v2, s[0:3], 0 offen
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 63, v0
	v_lshlrev_b32_e32 v3, 2, v3
	buffer_store_dword v1, v3, s[4:7], 0 offen
	s_endpgm
.Lfunc_end_buffer_ww_race:
	.size buffer_ww_race, .Lfunc_end_buffer_ww_race-buffer_ww_race
	.amdhsa_kernel buffer_ww_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl buffer_lane_race
	.type buffer_lane_race,@function
buffer_lane_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s2, 512
	s_mov_b32 s3, 0
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_lshlrev_b32_e32 v2, 2, v0
	buffer_load_dword v1, v2, s[0:3], 0 offen
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 31, v0
	v_lshlrev_b32_e32 v3, 2, v3
	buffer_store_dword v1, v3, s[4:7], 0 offen
	s_endpgm
.Lfunc_end_buffer_lane_race:
	.size buffer_lane_race, .Lfunc_end_buffer_lane_race-buffer_lane_race
	.amdhsa_kernel buffer_lane_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl buffer_short_ww_race
	.type buffer_short_ww_race,@function
buffer_short_ww_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s2, 512
	s_mov_b32 s3, 0
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_lshlrev_b32_e32 v2, 1, v0
	buffer_load_ushort v1, v2, s[0:3], 0 offen
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 63, v0
	v_lshlrev_b32_e32 v3, 1, v3
	buffer_store_short v1, v3, s[4:7], 0 offen
	s_endpgm
.Lfunc_end_buffer_short_ww_race:
	.size buffer_short_ww_race, .Lfunc_end_buffer_short_ww_race-buffer_short_ww_race
	.amdhsa_kernel buffer_short_ww_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl buffer_short_lane_race
	.type buffer_short_lane_race,@function
buffer_short_lane_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s2, 512
	s_mov_b32 s3, 0
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_lshlrev_b32_e32 v2, 1, v0
	buffer_load_ushort v1, v2, s[0:3], 0 offen
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 31, v0
	v_lshlrev_b32_e32 v3, 1, v3
	buffer_store_short v1, v3, s[4:7], 0 offen
	s_endpgm
.Lfunc_end_buffer_short_lane_race:
	.size buffer_short_lane_race, .Lfunc_end_buffer_short_lane_race-buffer_short_lane_race
	.amdhsa_kernel buffer_short_lane_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl outside_buffer
	.type outside_buffer,@function
outside_buffer:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s2, 512
	s_mov_b32 s3, 0
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	s_mov_b32 s2, 0
	s_mov_b32 s6, 0
	v_lshlrev_b32_e32 v2, 2, v0
	buffer_load_dword v1, v2, s[0:3], 0 offen
	s_waitcnt vmcnt(0)
	buffer_store_dword v1, v2, s[4:7], 0 offen
	s_endpgm
.Lfunc_end_outside_buffer:
	.size outside_buffer, .Lfunc_end_outside_buffer-outside_buffer
	.amdhsa_kernel outside_buffer
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl short_ww_race
	.type short_ww_race,@function
short_ww_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 1, v0
	global_load_ushort v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 63, v0
	v_lshlrev_b32_e32 v3, 1, v3
	global_store_short v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_short_ww_race:
	.size short_ww_race, .Lfunc_end_short_ww_race-short_ww_race
	.amdhsa_kernel short_ww_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl short_lane_race
	.type short_lane_race,@function
short_lane_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 1, v0
	global_load_ushort v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 31, v0
	v_lshlrev_b32_e32 v3, 1, v3
	global_store_short v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_short_lane_race:
	.size short_lane_race, .Lfunc_end_short_lane_race-short_lane_race
	.amdhsa_kernel short_lane_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl disjoint_halves
	.type disjoint_halves,@function
disjoint_halves:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 1, v0
	global_load_ushort v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 63, v0
	v_lshlrev_b32_e32 v3, 2, v3
	v_lshrrev_b32_e32 v4, 6, v0
	v_lshlrev_b32_e32 v4, 1, v4
	v_add_u32_e32 v3, v3, v4
	global_store_short v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_disjoint_halves:
	.size disjoint_halves, .Lfunc_end_disjoint_halves-disjoint_halves
	.amdhsa_kernel disjoint_halves
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl high_half_lane_race
	.type high_half_lane_race,@function
high_half_lane_race:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v3, 31, v0
	v_lshlrev_b32_e32 v3, 1, v3
	global_store_short_d16_hi v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_high_half_lane_race:
	.size high_half_lane_race, .Lfunc_end_high_half_lane_race-high_half_lane_race
	.amdhsa_kernel high_half_lane_race
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl same_high_half
	.type same_high_half,@function
same_high_half:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_or_b32_e32 v1, 0x3f800000, v0
	v_mov_b32_e32 v3, 0
	global_store_short_d16_hi v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_same_high_half:
	.size same_high_half, .Lfunc_end_same_high_half-same_high_half
	.amdhsa_kernel same_high_half
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl barrier_without_vm_wait
	.type barrier_without_vm_wait,@function
barrier_without_vm_wait:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_barrier
	v_xor_b32_e32 v3, 256, v2
	global_load_dword v2, v3, s[2:3]
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_barrier_without_vm_wait:
	.size barrier_without_vm_wait, .Lfunc_end_barrier_without_vm_wait-barrier_without_vm_wait
	.amdhsa_kernel barrier_without_vm_wait
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl wait_and_barrier
	.type wait_and_barrier,@function
wait_and_barrier:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_waitcnt vmcnt(0)
	s_barrier
	v_xor_b32_e32 v3, 256, v2
	global_load_dword v2, v3, s[2:3]
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_wait_and_barrier:
	.size wait_and_barrier, .Lfunc_end_wait_and_barrier-wait_and_barrier
	.amdhsa_kernel wait_and_barrier
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl scalar_without_vm_wait
	.type scalar_without_vm_wait,@function
scalar_without_vm_wait:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_barrier
	s_load_dword s4, s[2:3], 0
	s_waitcnt lgkmcnt(0)
	s_endpgm
.Lfunc_end_scalar_without_vm_wait:
	.size scalar_without_vm_wait, .Lfunc_end_scalar_without_vm_wait-scalar_without_vm_wait
	.amdhsa_kernel scalar_without_vm_wait
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl scalar_wait_and_barrier
	.type scalar_wait_and_barrier,@function
scalar_wait_and_barrier:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_waitcnt vmcnt(0)
	s_barrier
	s_load_dword s4, s[2:3], 0
	s_waitcnt lgkmcnt(0)
	s_endpgm
.Lfunc_end_scalar_wait_and_barrier:
	.size scalar_wait_and_barrier, .Lfunc_end_scalar_wait_and_barrier-scalar_wait_and_barrier
	.amdhsa_kernel scalar_wait_and_barrier
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl lds_source_without_vm_wait
	.type lds_source_without_vm_wait,@function
lds_source_without_vm_wait:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_barrier
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_readfirstlane_b32 s8, v2
	s_mov_b32 m0, s8
	v_xor_b32_e32 v3, 256, v2
	buffer_load_dword v3, s[4:7], 0 offen lds
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_lds_source_without_vm_wait:
	.size lds_source_without_vm_wait, .Lfunc_end_lds_source_without_vm_wait-lds_source_without_vm_wait
	.amdhsa_kernel lds_source_without_vm_wait
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl lds_source_wait_and_barrier
	.type lds_source_wait_and_barrier,@function
lds_source_wait_and_barrier:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	s_waitcnt vmcnt(0)
	s_barrier
	s_mov_b64 s[4:5], s[2:3]
	s_mov_b32 s6, 512
	s_mov_b32 s7, 0
	v_readfirstlane_b32 s8, v2
	s_mov_b32 m0, s8
	v_xor_b32_e32 v3, 256, v2
	buffer_load_dword v3, s[4:7], 0 offen lds
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_lds_source_wait_and_barrier:
	.size lds_source_wait_and_barrier, .Lfunc_end_lds_source_wait_and_barrier-lds_source_wait_and_barrier
	.amdhsa_kernel lds_source_wait_and_barrier
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl same_wave_reuse
	.type same_wave_reuse,@function
same_wave_reuse:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	global_store_dword v2, v1, s[2:3]
	global_load_dword v2, v2, s[2:3]
	s_waitcnt vmcnt(0)
	s_endpgm
.Lfunc_end_same_wave_reuse:
	.size same_wave_reuse, .Lfunc_end_same_wave_reuse-same_wave_reuse
	.amdhsa_kernel same_wave_reuse
		.amdhsa_group_segment_fixed_size 512
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 1
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 6
		.amdhsa_next_free_sgpr 9
	.end_amdhsa_kernel

	.text
	.globl same_log
	.type same_log,@function
same_log:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_mov_b32_e32 v3, 0
	global_load_dword v1, v3, s[0:1]
	s_waitcnt vmcnt(0)
	v_log_f32_e32 v1, v1
	global_store_dword v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_same_log:
	.size same_log, .Lfunc_end_same_log-same_log
	.amdhsa_kernel same_log
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel

	.text
	.globl different_log
	.type different_log,@function
different_log:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_lshlrev_b32_e32 v2, 2, v0
	global_load_dword v1, v2, s[0:1]
	s_waitcnt vmcnt(0)
	v_mov_b32_e32 v3, 0
	v_log_f32_e32 v1, v1
	global_store_dword v3, v1, s[2:3]
	s_endpgm
.Lfunc_end_different_log:
	.size different_log, .Lfunc_end_different_log-different_log
	.amdhsa_kernel different_log
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel

	.text
	.globl deep_commuted
	.type deep_commuted,@function
deep_commuted:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_mov_b32_e32 v3, 0
	global_load_dwordx2 v[8:9], v3, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v4, 32, v0
	v_cmp_eq_u32_e32 vcc, 0, v4
	v_cndmask_b32_e32 v5, v9, v8, vcc
	v_cndmask_b32_e32 v6, v8, v9, vcc
	v_add_f32_e32 v5, v5, v6
	v_mul_f32_e32 v5, v5, v8
	v_mul_f32_e32 v5, v5, v8
	v_mul_f32_e32 v5, v5, v8
	v_mul_f32_e32 v5, v5, v8
	v_mul_f32_e32 v5, v5, v8
	v_mul_f32_e32 v5, v5, v8
	global_store_dword v3, v5, s[2:3]
	s_endpgm
.Lfunc_end_deep_commuted:
	.size deep_commuted, .Lfunc_end_deep_commuted-deep_commuted
	.amdhsa_kernel deep_commuted
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel

	.text
	.globl ordered_difference
	.type ordered_difference,@function
ordered_difference:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_mov_b32_e32 v3, 0
	global_load_dwordx2 v[8:9], v3, s[0:1]
	s_waitcnt vmcnt(0)
	v_and_b32_e32 v4, 32, v0
	v_cmp_eq_u32_e32 vcc, 0, v4
	v_cndmask_b32_e32 v5, v9, v8, vcc
	v_cndmask_b32_e32 v6, v8, v9, vcc
	v_sub_f32_e32 v5, v5, v6
	global_store_dword v3, v5, s[2:3]
	s_endpgm
.Lfunc_end_ordered_difference:
	.size ordered_difference, .Lfunc_end_ordered_difference-ordered_difference
	.amdhsa_kernel ordered_difference
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel

	.text
	.globl same_pair_and_selected_halves
	.type same_pair_and_selected_halves,@function
same_pair_and_selected_halves:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_mov_b32_e32 v3, 0
	global_load_dword v1, v3, s[0:1]
	v_lshlrev_b32_e32 v4, 2, v0
	global_load_dword v7, v4, s[0:1]
	s_waitcnt vmcnt(0)
	v_lshlrev_b32_e32 v2, 16, v1
	v_and_b32_e32 v4, 0xffff0000, v1
	v_log_f32_e32 v2, v2
	v_log_f32_e32 v4, v4
	v_cvt_pk_bf16_f32 v5, v2, v4
	global_store_dword v3, v5, s[2:3]
	v_lshlrev_b32_e32 v6, 16, v7
	v_cvt_pk_bf16_f32 v5, v6, v4
	v_mov_b32_e32 v3, 4
	global_store_short_d16_hi v3, v5, s[2:3]
	v_cvt_pk_bf16_f32 v5, v2, v6
	v_mov_b32_e32 v3, 6
	global_store_short v3, v5, s[2:3]
	s_endpgm
.Lfunc_end_same_pair_and_selected_halves:
	.size same_pair_and_selected_halves, .Lfunc_end_same_pair_and_selected_halves-same_pair_and_selected_halves
	.amdhsa_kernel same_pair_and_selected_halves
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel

	.text
	.globl swapped_pair
	.type swapped_pair,@function
swapped_pair:
	s_load_dwordx4 s[0:3], s[0:1], 0x0
	s_waitcnt lgkmcnt(0)
	v_mov_b32_e32 v3, 0
	global_load_dword v1, v3, s[0:1]
	s_waitcnt vmcnt(0)
	v_lshlrev_b32_e32 v2, 16, v1
	v_and_b32_e32 v4, 0xffff0000, v1
	v_log_f32_e32 v2, v2
	v_log_f32_e32 v4, v4
	v_and_b32_e32 v6, 32, v0
	v_cmp_eq_u32_e32 vcc, 0, v6
	v_cndmask_b32_e32 v7, v4, v2, vcc
	v_cndmask_b32_e32 v8, v2, v4, vcc
	v_cvt_pk_bf16_f32 v5, v7, v8
	global_store_dword v3, v5, s[2:3]
	s_endpgm
.Lfunc_end_swapped_pair:
	.size swapped_pair, .Lfunc_end_swapped_pair-swapped_pair
	.amdhsa_kernel swapped_pair
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_private_segment_fixed_size 0
		.amdhsa_kernarg_size 16
		.amdhsa_user_sgpr_count 2
		.amdhsa_user_sgpr_kernarg_segment_ptr 1
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
		.amdhsa_next_free_vgpr 10
		.amdhsa_next_free_sgpr 4
	.end_amdhsa_kernel
