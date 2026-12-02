import challenge

set_option maxHeartbeats 10000000
set_option maxRecDepth 16384

noncomputable section

namespace VoltaProofs

def Pf (x : ℝ) : ℝ := Real.exp ((x * (((x * (9577081 / 2 ^ 28 : ℝ)) * x) + (6693141 / 2 ^ 23 : ℝ))) * (2 : ℝ))
def Qf (x : ℝ) : ℝ := Real.exp ((2 : ℝ) * ((7186705221432913 / 2 ^ 53 : ℝ) * (x + ((((6444110634811895 / 2 ^ 57 : ℝ) * x) * x) * x))))
def Ef (x : ℝ) : ℝ := x * (Pf x - Qf x) / ((Pf x + 1) * (Qf x + 1))
def δ2 : ℝ := 6693141 / 2 ^ 23 - 7186705221432913 / 2 ^ 53
def e1 : ℝ := 7186705221432913 / 2 ^ 53 * (6444110634811895 / 2 ^ 57) - 9577081 / 2 ^ 28
def T8 (y : ℝ) : ℝ := 1 + y + y^2/2 + y^3/6 + y^4/24 + y^5/120 + y^6/720 + y^7/5040 + y^8/40320
def ya (a : ℝ) : ℝ := 2 * (7978/10000) * (a + 447/10000 * a^3)
def Good (a b : ℝ) : Prop := ∀ x, a ≤ x → x ≤ b → |Ef x| ≤ (0.000000008 : ℝ)

theorem T8_le {y : ℝ} (hy : 0 ≤ y) : T8 y ≤ Real.exp y := by
  have h := Real.sum_le_exp_of_nonneg hy 9
  simp only [Finset.sum_range_succ, Finset.sum_range_zero] at h
  norm_num [Nat.factorial] at h
  unfold T8
  linarith

theorem glue {a b c : ℝ} (h1 : Good a b) (h2 : Good b c) : Good a c := by
  intro x hax hxc
  rcases le_total x b with h | h
  · exact h1 x hax h
  · exact h2 x h hxc

theorem ya_le (k d a x : ℝ) (hk : 7978/10000 ≤ k) (hd : 447/10000 ≤ d) (ha : 0 ≤ a) (hax : a ≤ x) :
    ya a ≤ 2 * (k * (x + (((d * x) * x) * x))) := by
  have hx0 : 0 ≤ x := le_trans ha hax
  have h3 : a^3 ≤ x^3 := pow_le_pow_left₀ ha hax 3
  have e : ((d * x) * x) * x = d * x^3 := by ring
  rw [e]
  unfold ya
  have h1 : 7978/10000 * a ≤ k * x := mul_le_mul hk hax ha (by linarith)
  have h2 : 447/10000 * a^3 ≤ d * x^3 := mul_le_mul hd h3 (pow_nonneg ha 3) (by linarith)
  have h4 : 7978/10000 * (447/10000 * a^3) ≤ k * (d * x^3) :=
    mul_le_mul hk h2 (by positivity) (by linarith)
  linarith

theorem interval (a b D : ℝ)
    (h : 0 ≤ a ∧ a ≤ b ∧ 0 ≤ D ∧ D ≤ 1/1000 ∧ b * (δ2 - e1 * a^2) ≤ D ∧ b * (e1 * b^2 - δ2) ≤ D ∧
      1 ≤ T8 (ya a) ∧
      b * (2*D + 4*D^2) * T8 (ya a) ≤ (0.000000008:ℝ) * (1 - 2*D) * (T8 (ya a) + 1)^2) :
    Good a b := by
  obtain ⟨ha, hab, hD0, hDs, hD1, hD2, hL1, hmain⟩ := h
  intro x hax hxb
  have hε : (0.000000008 : ℝ) = 1 / 125000000 := by norm_num
  rw [hε] at hmain ⊢
  obtain ⟨L, hLdef⟩ : ∃ L, L = T8 (ya a) := ⟨_, rfl⟩
  rw [← hLdef] at hL1 hmain
  have hx0 : 0 ≤ x := le_trans ha hax
  have hb0 : 0 ≤ b := le_trans hx0 hxb
  have he1 : 0 < e1 := by unfold e1; norm_num
  have hx2a : a^2 ≤ x^2 := pow_le_pow_left₀ ha hax 2
  have hx2b : x^2 ≤ b^2 := pow_le_pow_left₀ hx0 hxb 2
  have hm1 : e1 * a^2 ≤ e1 * x^2 := mul_le_mul_of_nonneg_left hx2a he1.le
  have hm2 : e1 * x^2 ≤ e1 * b^2 := mul_le_mul_of_nonneg_left hx2b he1.le
  obtain ⟨Δ, hΔ⟩ : ∃ Δ, Δ = x * (δ2 - e1 * x^2) := ⟨_, rfl⟩
  have hlo : -D ≤ Δ := by
    rw [hΔ]
    rcases le_or_gt 0 (δ2 - e1 * x^2) with hu | hu
    · have := mul_nonneg hx0 hu; linarith
    · have h1 : b * (δ2 - e1 * x^2) ≤ x * (δ2 - e1 * x^2) :=
        mul_le_mul_of_nonpos_right hxb hu.le
      have h2 : b * (δ2 - e1 * b^2) ≤ b * (δ2 - e1 * x^2) :=
        mul_le_mul_of_nonneg_left (by linarith) hb0
      linarith
  have hhi : Δ ≤ D := by
    rw [hΔ]
    rcases le_or_gt (δ2 - e1 * x^2) 0 with hu | hu
    · have := mul_nonneg hx0 (neg_nonneg.mpr hu); linarith
    · have h1 : x * (δ2 - e1 * x^2) ≤ b * (δ2 - e1 * x^2) :=
        mul_le_mul_of_nonneg_right hxb hu.le
      have h2 : b * (δ2 - e1 * x^2) ≤ b * (δ2 - e1 * a^2) :=
        mul_le_mul_of_nonneg_left (by linarith) hb0
      linarith
  have hΔsq : Δ^2 ≤ D^2 := sq_le_sq' hlo hhi
  have h2D : |2 * Δ| ≤ 2 * D := by
    rw [abs_mul, abs_two]; have := abs_le.mpr ⟨hlo, hhi⟩; linarith
  have h2Δ : |2 * Δ| ≤ 1 := by linarith
  obtain ⟨R, hR⟩ : ∃ R, R = Real.exp (2 * Δ) := ⟨_, rfl⟩
  have hR1 : |R - 1 - 2 * Δ| ≤ (2 * Δ)^2 := by rw [hR]; exact Real.abs_exp_sub_one_sub_id_le h2Δ
  have hR2 : 2 * Δ + 1 ≤ R := by rw [hR]; exact Real.add_one_le_exp _
  have hsplit : x * (((x * (9577081 / 2 ^ 28 : ℝ)) * x) + (6693141 / 2 ^ 23 : ℝ)) * (2:ℝ)
      = (2:ℝ) * ((7186705221432913 / 2 ^ 53 : ℝ) * (x + ((((6444110634811895 / 2 ^ 57 : ℝ) * x) * x) * x))) + 2 * Δ := by
    rw [hΔ]; unfold δ2 e1; ring
  have hPQ : Pf x = Qf x * R := by
    unfold Pf Qf; rw [hsplit, Real.exp_add, hR]
  have hEf : Ef x = x * Qf x * (R - 1) / ((Qf x * R + 1) * (Qf x + 1)) := by
    unfold Ef; rw [hPQ]; ring
  have hQ0 : 0 < Qf x := Real.exp_pos _
  have hQL : L ≤ Qf x := by
    rw [hLdef]
    have h0 : 0 ≤ ya a := by unfold ya; have := pow_nonneg ha 3; linarith
    calc T8 (ya a) ≤ Real.exp (ya a) := T8_le h0
      _ ≤ Qf x := by
        unfold Qf
        exact Real.exp_le_exp.mpr (ya_le _ _ a x (by norm_num) (by norm_num) ha hax)
  clear hsplit hPQ
  have hQ1 : 1 ≤ Qf x := le_trans hL1 hQL
  have hL0 : 0 < L := by linarith
  have hkey : Qf x * (L+1)^2 ≤ L * (Qf x + 1)^2 := by
    have h1 : 0 ≤ Qf x * L - 1 := by
      have := mul_le_mul hQ1 hL1 zero_le_one (by linarith)
      linarith
    have h2 := mul_nonneg (sub_nonneg.mpr hQL) h1
    linarith
  have hm0 : 0 ≤ 2 * D + 4 * D^2 := add_nonneg (by linarith) (by positivity)
  have hbm : b * (2*D + 4*D^2) * Qf x ≤ 1/125000000 * (1 - 2*D) * (Qf x + 1)^2 := by
    have hLL : 0 < (L+1)^2 := pow_pos (by linarith) 2
    have hbm0 : 0 ≤ b * (2*D + 4*D^2) := mul_nonneg hb0 hm0
    have : b * (2*D + 4*D^2) * Qf x * (L+1)^2 ≤ 1/125000000 * (1 - 2*D) * (Qf x + 1)^2 * (L+1)^2 := by
      calc b * (2*D + 4*D^2) * Qf x * (L+1)^2 = b * (2*D + 4*D^2) * (Qf x * (L+1)^2) := by ring
        _ ≤ b * (2*D + 4*D^2) * (L * (Qf x + 1)^2) := mul_le_mul_of_nonneg_left hkey hbm0
        _ = (b * (2*D + 4*D^2) * L) * (Qf x + 1)^2 := by ring
        _ ≤ (1/125000000 * (1 - 2*D) * (L+1)^2) * (Qf x + 1)^2 :=
            mul_le_mul_of_nonneg_right hmain (sq_nonneg _)
        _ = 1/125000000 * (1 - 2*D) * (Qf x + 1)^2 * (L+1)^2 := by ring
    exact le_of_mul_le_mul_right this hLL
  have hRpos : 0 < R := by rw [hR]; exact Real.exp_pos _
  have hden : 0 < (Qf x * R + 1) * (Qf x + 1) := by
    have : 0 < Qf x * R := mul_pos hQ0 hRpos
    exact mul_pos (by linarith) (by linarith)
  rw [hEf, abs_div, abs_of_pos hden, div_le_iff₀ hden, abs_mul, abs_mul, abs_of_nonneg hx0,
    abs_of_pos hQ0]
  have hRm : |R - 1| ≤ 2 * D + 4 * D^2 := by
    have h1 : |R - 1| ≤ |R - 1 - 2 * Δ| + |2 * Δ| := by
      have := abs_add_le (R - 1 - 2 * Δ) (2 * Δ)
      rwa [sub_add_cancel] at this
    linarith
  have hRlo : 1 - 2 * D ≤ R := by linarith
  have h1 : x * Qf x * |R - 1| ≤ b * (2*D + 4*D^2) * Qf x := by
    calc x * Qf x * |R - 1| ≤ b * Qf x * (2*D + 4*D^2) :=
          mul_le_mul (mul_le_mul_of_nonneg_right hxb hQ0.le) hRm (abs_nonneg _) (mul_nonneg hb0 hQ0.le)
      _ = b * (2*D + 4*D^2) * Qf x := by ring
  have h2 : (1 - 2*D) * (Qf x + 1) ≤ Qf x * R + 1 := by
    have := mul_le_mul_of_nonneg_left hRlo hQ0.le
    linarith
  have h3 : (1 - 2*D) * (Qf x + 1) * (Qf x + 1) ≤ (Qf x * R + 1) * (Qf x + 1) :=
    mul_le_mul_of_nonneg_right h2 (by linarith)
  linarith

theorem exp_lower (z x : ℝ) (hx : 0 ≤ x) (hz : x / 6 ≤ z - 23) : 250000000 * x ≤ Real.exp z := by
  have h24 : (2.7:ℝ)^24 ≤ Real.exp 24 := by
    have h1 := Real.exp_one_gt_d9
    have h2 : Real.exp 24 = Real.exp 1 ^ 24 := by rw [← Real.exp_nat_mul]; norm_num
    rw [h2]; exact pow_le_pow_left₀ (by norm_num) (by linarith) 24
  have h3 : Real.exp z = Real.exp 24 * Real.exp (z - 24) := by rw [← Real.exp_add]; ring_nf
  have h4 : z - 24 + 1 ≤ Real.exp (z - 24) := Real.add_one_le_exp _
  have h5 : 2.7^24 * (x / 6) ≤ Real.exp 24 * Real.exp (z - 24) :=
    mul_le_mul h24 (by linarith) (by positivity) (Real.exp_pos _).le
  have hc : (250000000:ℝ) * 6 ≤ (2.7:ℝ)^24 := by norm_num
  have h6 := mul_le_mul_of_nonneg_right hc hx
  rw [h3]
  linarith

theorem tail : ∀ x, 6 ≤ x → |Ef x| ≤ (0.000000008:ℝ) := by
  intro x hx
  have hε : (0.000000008 : ℝ) = 1 / 125000000 := by norm_num
  rw [hε]
  have hx0 : 0 ≤ x := by linarith
  have h3 : 216 ≤ x^3 := by
    have := pow_le_pow_left₀ (by norm_num : (0:ℝ) ≤ 6) hx 3
    norm_num at this; linarith
  have hP : 250000000 * x ≤ Pf x := by
    unfold Pf
    apply exp_lower _ _ hx0
    have e : x * (((x * (9577081 / 2 ^ 28 : ℝ)) * x) + (6693141 / 2 ^ 23 : ℝ)) * 2
        = (2 * (9577081 / 2 ^ 28 : ℝ)) * x^3 + (2 * (6693141 / 2 ^ 23 : ℝ)) * x := by ring
    rw [e]
    norm_num
    linarith
  have hQ : 250000000 * x ≤ Qf x := by
    unfold Qf
    apply exp_lower _ _ hx0
    have e : (2:ℝ) * ((7186705221432913 / 2 ^ 53 : ℝ) * (x + ((((6444110634811895 / 2 ^ 57 : ℝ) * x) * x) * x)))
        = (2 * (7186705221432913 / 2 ^ 53 : ℝ) * (6444110634811895 / 2 ^ 57 : ℝ)) * x^3
          + (2 * (7186705221432913 / 2 ^ 53 : ℝ)) * x := by ring
    rw [e]
    norm_num
    linarith
  have hP0 : 0 < Pf x := Real.exp_pos _
  have hQ0 : 0 < Qf x := Real.exp_pos _
  have hden : 0 < (Pf x + 1) * (Qf x + 1) := mul_pos (by linarith) (by linarith)
  unfold Ef
  rw [abs_div, abs_of_pos hden, div_le_iff₀ hden, abs_mul, abs_of_nonneg hx0]
  have hPQ : |Pf x - Qf x| ≤ Pf x + Qf x := by
    rw [abs_le]; constructor <;> linarith
  have h1 : x * |Pf x - Qf x| ≤ x * (Pf x + Qf x) := mul_le_mul_of_nonneg_left hPQ hx0
  have hxq : x ≤ 1/250000000 * Qf x := by linarith
  have hxp : x ≤ 1/250000000 * Pf x := by linarith
  have h2 : x * Pf x ≤ (1/250000000 * Qf x) * Pf x := mul_le_mul_of_nonneg_right hxq hP0.le
  have h4 : x * Qf x ≤ (1/250000000 * Pf x) * Qf x := mul_le_mul_of_nonneg_right hxp hQ0.le
  linarith

theorem Pf_neg (x : ℝ) : Pf (-x) = (Pf x)⁻¹ := by
  unfold Pf
  rw [← Real.exp_neg]; congr 1; ring

theorem Qf_neg (x : ℝ) : Qf (-x) = (Qf x)⁻¹ := by
  unfold Qf
  rw [← Real.exp_neg]; congr 1; ring

theorem Ef_neg (x : ℝ) : Ef (-x) = Ef x := by
  have hP0 : 0 < Pf x := Real.exp_pos _
  have hQ0 : 0 < Qf x := Real.exp_pos _
  have hP1 : Pf x + 1 ≠ 0 := by linarith
  have hQ1 : Qf x + 1 ≠ 0 := by linarith
  have hP1' : 1 + Pf x ≠ 0 := by linarith
  have hQ1' : 1 + Qf x ≠ 0 := by linarith
  have hP2 : Pf x ≠ 0 := hP0.ne'
  have hQ2 : Qf x ≠ 0 := hQ0.ne'
  unfold Ef
  rw [Pf_neg, Qf_neg]
  field_simp
  ring

theorem good06 : Good 0 6 := by
  have g : Good 0 0.1 := interval 0 0.1 (0.1 * (δ2 - e1 * 0^2)) (by norm_num [T8, ya, δ2, e1])
  have g := glue g (interval 0.1 0.2 (0.2 * (δ2 - e1 * 0.1^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.2 0.3 (0.3 * (δ2 - e1 * 0.2^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.3 0.4 (0.4 * (δ2 - e1 * 0.3^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.4 0.5 (0.5 * (δ2 - e1 * 0.4^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.5 0.55 (0.55 * (δ2 - e1 * 0.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.55 0.6 (0.6 * (δ2 - e1 * 0.55^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.6 0.65 (0.65 * (δ2 - e1 * 0.6^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.65 0.7 (0.7 * (δ2 - e1 * 0.65^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.7 0.75 (0.75 * (δ2 - e1 * 0.7^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.75 0.8 (0.8 * (δ2 - e1 * 0.75^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.8 0.85 (0.85 * (δ2 - e1 * 0.8^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.85 0.9 (0.9 * (δ2 - e1 * 0.85^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.9 0.95 (0.95 * (δ2 - e1 * 0.9^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 0.95 1 (1 * (δ2 - e1 * 0.95^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1 1.05 (1.05 * (δ2 - e1 * 1^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.05 1.1 (1.1 * (δ2 - e1 * 1.05^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.1 1.15 (1.15 * (δ2 - e1 * 1.1^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.15 1.2 (1.2 * (δ2 - e1 * 1.15^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.2 1.25 (1.25 * (δ2 - e1 * 1.2^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.25 1.3 (1.3 * (δ2 - e1 * 1.25^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.3 1.35 (1.35 * (δ2 - e1 * 1.3^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.35 1.4 (1.4 * (δ2 - e1 * 1.35^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.4 1.45 (1.45 * (δ2 - e1 * 1.4^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.45 1.5 (1.5 * (δ2 - e1 * 1.45^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.5 1.55 (1.55 * (δ2 - e1 * 1.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.55 1.6 (1.6 * (δ2 - e1 * 1.55^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.6 1.65 (1.65 * (δ2 - e1 * 1.6^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.65 1.7 (1.7 * (δ2 - e1 * 1.65^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.7 1.75 (1.75 * (δ2 - e1 * 1.7^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.75 1.8 (1.8 * (δ2 - e1 * 1.75^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.8 1.85 (1.85 * (δ2 - e1 * 1.8^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.85 1.9 (1.9 * (δ2 - e1 * 1.85^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.9 1.95 (1.95 * (δ2 - e1 * 1.9^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 1.95 2 (2 * (δ2 - e1 * 1.95^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 2 2.25 (2.25 * (δ2 - e1 * 2^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 2.25 2.5 (2.5 * (δ2 - e1 * 2.25^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 2.5 2.75 (2.75 * (δ2 - e1 * 2.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 2.75 3 (3 * (δ2 - e1 * 2.75^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 3 3.5 (3.5 * (δ2 + e1 * 3.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 3.5 4 (4 * (δ2 + e1 * 4^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 4 4.5 (4.5 * (δ2 + e1 * 4.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 4.5 5 (5 * (δ2 + e1 * 5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 5 5.5 (5.5 * (δ2 + e1 * 5.5^2)) (by norm_num [T8, ya, δ2, e1]))
  have g := glue g (interval 5.5 6 (6 * (δ2 + e1 * 6^2)) (by norm_num [T8, ya, δ2, e1]))
  exact g

theorem main (x : ℝ) : |Ef x| ≤ (0.000000008:ℝ) := by
  have hnn : ∀ x : ℝ, 0 ≤ x → |Ef x| ≤ (0.000000008:ℝ) := by
    intro x hx
    rcases le_total x 6 with h | h
    · exact good06 x hx h
    · exact tail x h
  rcases le_total 0 x with h | h
  · exact hnn x h
  · rw [← Ef_neg]; exact hnn (-x) (by linarith)

theorem key (x y : ℝ) (h : x = y) :
    |(((x * ((Pf x - (1 : ℝ)) / (Pf x + (1 : ℝ)))) + x) * (0.5 : ℝ)) -
      (((0.5 : ℝ) * y) * ((1 : ℝ) + ((Qf y - (1 : ℝ)) / (Qf y + (1 : ℝ)))))| ≤ (0.000000008 : ℝ) := by
  subst h
  have hP0 : 0 < Pf x := Real.exp_pos _
  have hQ0 : 0 < Qf x := Real.exp_pos _
  have hP1 : Pf x + 1 ≠ 0 := by linarith
  have hQ1 : Qf x + 1 ≠ 0 := by linarith
  have e : (((x * ((Pf x - (1 : ℝ)) / (Pf x + (1 : ℝ)))) + x) * (0.5 : ℝ)) -
      (((0.5 : ℝ) * x) * ((1 : ℝ) + ((Qf x - (1 : ℝ)) / (Qf x + (1 : ℝ))))) = Ef x := by
    unfold Ef
    field_simp
    ring
  rw [e]
  exact main x

theorem c_0 : VoltaChallenge.c_0 := by
  unfold VoltaChallenge.c_0
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_1 : VoltaChallenge.c_1 := by
  unfold VoltaChallenge.c_1
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_16 : VoltaChallenge.c_16 := by
  unfold VoltaChallenge.c_16
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_256 : VoltaChallenge.c_256 := by
  unfold VoltaChallenge.c_256
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_272 : VoltaChallenge.c_272 := by
  unfold VoltaChallenge.c_272
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_1024 : VoltaChallenge.c_1024 := by
  unfold VoltaChallenge.c_1024
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_1025 : VoltaChallenge.c_1025 := by
  unfold VoltaChallenge.c_1025
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)
theorem c_3104 : VoltaChallenge.c_3104 := by
  unfold VoltaChallenge.c_3104
  intros
  rename_i x0 x1 x2
  exact key x0 x2 (by simp only [x0, x2]; ring)

end VoltaProofs
