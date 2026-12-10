	.amdgcn_target "amdgcn-amd-amdhsa--gfx950:xnack-"
	.text
	.globl load_word_end
	.type load_word_end,@function
load_word_end:
	v_mov_b32_e32 v0, 0xfffffffc
	v_mov_b32_e32 v1, 0xffffffff
	global_load_dword v2, v[0:1], off
	s_endpgm
.Lfunc_end_load_word_end:
	.size load_word_end, .Lfunc_end_load_word_end-load_word_end
	.amdhsa_kernel load_word_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl load_half_end
	.type load_half_end,@function
load_half_end:
	v_mov_b32_e32 v0, 0xfffffffe
	v_mov_b32_e32 v1, 0xffffffff
	global_load_ushort v2, v[0:1], off
	s_endpgm
.Lfunc_end_load_half_end:
	.size load_half_end, .Lfunc_end_load_half_end-load_half_end
	.amdhsa_kernel load_half_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl load_tuple_end
	.type load_tuple_end,@function
load_tuple_end:
	v_mov_b32_e32 v0, 0xfffffff8
	v_mov_b32_e32 v1, 0xffffffff
	global_load_dwordx2 v[2:3], v[0:1], off
	s_endpgm
.Lfunc_end_load_tuple_end:
	.size load_tuple_end, .Lfunc_end_load_tuple_end-load_tuple_end
	.amdhsa_kernel load_tuple_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl store_word_end
	.type store_word_end,@function
store_word_end:
	v_mov_b32_e32 v0, 0xfffffffc
	v_mov_b32_e32 v1, 0xffffffff
	v_mov_b32_e32 v2, 0
	global_store_dword v[0:1], v2, off
	s_endpgm
.Lfunc_end_store_word_end:
	.size store_word_end, .Lfunc_end_store_word_end-store_word_end
	.amdhsa_kernel store_word_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl store_half_end
	.type store_half_end,@function
store_half_end:
	v_mov_b32_e32 v0, 0xfffffffe
	v_mov_b32_e32 v1, 0xffffffff
	v_mov_b32_e32 v2, 0
	global_store_short v[0:1], v2, off
	s_endpgm
.Lfunc_end_store_half_end:
	.size store_half_end, .Lfunc_end_store_half_end-store_half_end
	.amdhsa_kernel store_half_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl store_high_half_end
	.type store_high_half_end,@function
store_high_half_end:
	v_mov_b32_e32 v0, 0xfffffffe
	v_mov_b32_e32 v1, 0xffffffff
	v_mov_b32_e32 v2, 0
	global_store_short_d16_hi v[0:1], v2, off
	s_endpgm
.Lfunc_end_store_high_half_end:
	.size store_high_half_end, .Lfunc_end_store_high_half_end-store_high_half_end
	.amdhsa_kernel store_high_half_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl store_tuple_end
	.type store_tuple_end,@function
store_tuple_end:
	v_mov_b32_e32 v0, 0xfffffff8
	v_mov_b32_e32 v1, 0xffffffff
	v_mov_b32_e32 v2, 0
	v_mov_b32_e32 v3, 1
	global_store_dwordx2 v[0:1], v[2:3], off
	s_endpgm
.Lfunc_end_store_tuple_end:
	.size store_tuple_end, .Lfunc_end_store_tuple_end-store_tuple_end
	.amdhsa_kernel store_tuple_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl load_word_before_end
	.type load_word_before_end,@function
load_word_before_end:
	v_mov_b32_e32 v0, 0xfffffff8
	v_mov_b32_e32 v1, 0xffffffff
	global_load_dword v2, v[0:1], off
	s_endpgm
.Lfunc_end_load_word_before_end:
	.size load_word_before_end, .Lfunc_end_load_word_before_end-load_word_before_end
	.amdhsa_kernel load_word_before_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl scalar_load_end
	.type scalar_load_end,@function
scalar_load_end:
	s_mov_b32 s0, 0xfffffffc
	s_mov_b32 s1, 0xffffffff
	s_load_dword s2, s[0:1], 0
	s_endpgm
.Lfunc_end_scalar_load_end:
	.size scalar_load_end, .Lfunc_end_scalar_load_end-scalar_load_end
	.amdhsa_kernel scalar_load_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl scalar_tuple_end
	.type scalar_tuple_end,@function
scalar_tuple_end:
	s_mov_b32 s0, 0xfffffff0
	s_mov_b32 s1, 0xffffffff
	s_load_dwordx4 s[4:7], s[0:1], 0
	s_endpgm
.Lfunc_end_scalar_tuple_end:
	.size scalar_tuple_end, .Lfunc_end_scalar_tuple_end-scalar_tuple_end
	.amdhsa_kernel scalar_tuple_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel

	.text
	.globl scalar_base_load_end
	.type scalar_base_load_end,@function
scalar_base_load_end:
	s_mov_b32 s0, 0xfffffffc
	s_mov_b32 s1, 0xffffffff
	v_mov_b32_e32 v0, 0
	global_load_dword v2, v0, s[0:1]
	s_endpgm
.Lfunc_end_scalar_base_load_end:
	.size scalar_base_load_end, .Lfunc_end_scalar_base_load_end-scalar_base_load_end
	.amdhsa_kernel scalar_base_load_end
		.amdhsa_group_segment_fixed_size 0
		.amdhsa_user_sgpr_count 0
		.amdhsa_user_sgpr_kernarg_segment_ptr 0
		.amdhsa_system_sgpr_workgroup_id_x 0
		.amdhsa_system_sgpr_workgroup_id_y 0
		.amdhsa_system_sgpr_workgroup_id_z 0
		.amdhsa_system_vgpr_workitem_id 0
	.end_amdhsa_kernel
