import challenge

set_option maxRecDepth 16384
set_option maxHeartbeats 0

namespace VoltaProofs

lemma f2 (z : ℝ) (hz : 0 ≤ z) : 4*z*Real.exp z ≤ (Real.exp z + 1)^2 := by
  have hp : 1 + z + z^2/2 + z^3/6 ≤ Real.exp z := by
    have := Real.sum_le_exp_of_nonneg hz 4
    norm_num [Finset.sum_range_succ, Nat.factorial] at this
    linarith
  have hpoly : 4*z ≤ Real.exp z + 2 := by
    nlinarith [mul_nonneg hz (sq_nonneg (z - 33/20)), sq_nonneg (z - 33/20)]
  nlinarith [mul_le_mul_of_nonneg_right hpoly (Real.exp_pos z).le]

lemma core (k y : ℝ) (hk1 : k ≤ 1) (hk0 : 1 - 138/10^10 ≤ k) (hy : 0 ≤ y) :
    Real.exp y - Real.exp (k*y) ≤ 4/10^9 * ((Real.exp y + 1) * (Real.exp (k*y) + 1)) := by
  have hz : 0 ≤ k*y := by nlinarith
  have hV0 : 0 < Real.exp (k*y) := Real.exp_pos _
  have hU0 : 0 < Real.exp y := Real.exp_pos _
  rcases le_or_gt y (10^5) with hyb | hyb
  · have hU : Real.exp y = Real.exp (k*y) * Real.exp ((1-k)*y) := by
      rw [← Real.exp_add]; congr 1; ring
    have hR1 : 1 ≤ Real.exp ((1-k)*y) := Real.one_le_exp (by nlinarith)
    have hF1 : Real.exp ((1-k)*y) * (1 - (1-k)*y) ≤ 1 := by
      have h1 := Real.add_one_le_exp (-((1-k)*y))
      have h2 : Real.exp ((1-k)*y) * Real.exp (-((1-k)*y)) = 1 := by
        rw [← Real.exp_add]; simp
      nlinarith [mul_le_mul_of_nonneg_left h1 (by linarith : (0:ℝ) ≤ Real.exp ((1-k)*y))]
    have hδy : (1-k)*y ≤ 138/10^10 * 10^5 := by
      nlinarith [mul_nonneg hy (by linarith : (0:ℝ) ≤ 138/10^10 - (1-k))]
    have hRb : Real.exp ((1-k)*y) ≤ 10014/10000 := by
      nlinarith [mul_le_mul_of_nonneg_left hδy (by linarith : (0:ℝ) ≤ Real.exp ((1-k)*y))]
    have hδz : (1-k)*y ≤ 13801/10^12 * (k*y) := by
      nlinarith [mul_nonneg hy (by linarith : (0:ℝ) ≤ 13801/10^12 * k - (1-k))]
    have hF2 := f2 (k*y) hz
    rw [hU]
    generalize Real.exp ((1-k)*y) = R at hR1 hF1 hRb ⊢
    generalize Real.exp (k*y) = V at hV0 hF2 ⊢
    have hR0 : 0 ≤ R := by linarith
    have hVR0 : 0 ≤ V*R := mul_nonneg hV0.le hR0
    have h1 : V*(R-1) ≤ V*(R*((1-k)*y)) := mul_le_mul_of_nonneg_left (by linarith) hV0.le
    have h2 : V*R*((1-k)*y) ≤ V*R*(13801/10^12*(k*y)) := mul_le_mul_of_nonneg_left hδz hVR0
    have h3 : R*(4*(k*y)*V) ≤ R*(V+1)^2 := mul_le_mul_of_nonneg_left hF2 hR0
    have hVR : V ≤ V*R := le_mul_of_one_le_right hV0.le hR1
    have h4i : (V+1)^2 ≤ (V*R+1)*(V+1) := by
      rw [sq]; exact mul_le_mul_of_nonneg_right (by linarith) (by linarith)
    have h4 : R*(V+1)^2 ≤ R*((V*R+1)*(V+1)) := mul_le_mul_of_nonneg_left h4i hR0
    have hD : 0 ≤ (V*R+1)*(V+1) := mul_nonneg (by linarith) (by linarith)
    have h5 : R*((V*R+1)*(V+1)) ≤ 10014/10000*((V*R+1)*(V+1)) :=
      mul_le_mul_of_nonneg_right hRb hD
    linarith
  · have hz2 : 99999 ≤ k*y := by
      nlinarith [mul_nonneg (by linarith : (0:ℝ) ≤ k - (1 - 138/10^10)) hy]
    have hq := Real.quadratic_le_exp_of_nonneg hz
    have hsq : (99999:ℝ) * 99999 ≤ (k*y) * (k*y) := mul_self_le_mul_self (by norm_num) hz2
    have hV : 10^9/4 ≤ Real.exp (k*y) := by nlinarith
    have h1 : 1 ≤ 4/10^9 * (Real.exp (k*y) + 1) := by linarith
    nlinarith [mul_le_mul_of_nonneg_left h1 (by linarith : (0:ℝ) ≤ Real.exp y + 1)]

lemma branch (k x : ℝ) (hk1 : k ≤ 1) (hk0 : 1 - 138/10^10 ≤ k) :
    |1 / (Real.exp (-(k*x)) + 1) - 1 / (1 + Real.exp (-x))| ≤ 4/10^9 := by
  rcases le_or_gt 0 x with hx | hx
  · have hc := core k x hk1 hk0 hx
    have hle : Real.exp (k*x) ≤ Real.exp x := Real.exp_le_exp.mpr (by nlinarith)
    have key : 1 / (Real.exp (-(k*x)) + 1) - 1 / (1 + Real.exp (-x))
        = -((Real.exp x - Real.exp (k*x)) / ((Real.exp x + 1) * (Real.exp (k*x) + 1))) := by
      rw [Real.exp_neg, Real.exp_neg]
      field_simp
      ring
    rw [key, abs_neg, abs_of_nonneg (div_nonneg (by linarith) (by positivity)),
      div_le_iff₀ (by positivity)]
    exact hc
  · have hc := core k (-x) hk1 hk0 (by linarith)
    have hle : Real.exp (k*(-x)) ≤ Real.exp (-x) := Real.exp_le_exp.mpr (by nlinarith)
    have e1 : -(k*x) = k*(-x) := by ring
    rw [e1]
    have key : 1 / (Real.exp (k*(-x)) + 1) - 1 / (1 + Real.exp (-x))
        = (Real.exp (-x) - Real.exp (k*(-x))) / ((Real.exp (-x) + 1) * (Real.exp (k*(-x)) + 1)) := by
      field_simp
      ring
    rw [key, abs_of_nonneg (div_nonneg (by linarith) (by positivity)),
      div_le_iff₀ (by positivity)]
    exact hc

lemma overflow (x p : ℝ) (hx : 87 < x) (hp0 : 0 ≤ p) (hp : p ≤ 1/10^20) :
    |1/(p+1) - 1/(1+Real.exp (-x))| ≤ 4/10^9 := by
  have hq0 : 0 < Real.exp (-x) := Real.exp_pos _
  have h1 : x/10 + 1 ≤ Real.exp (x/10) := Real.add_one_le_exp _
  have h2 : (97/10:ℝ)^10 ≤ Real.exp (x/10)^10 := pow_le_pow_left₀ (by norm_num) (by linarith) 10
  have h3 : Real.exp (x/10)^10 = Real.exp x := by
    rw [← Real.exp_nat_mul]; congr 1; push_cast; ring
  have h4 : Real.exp (-x) * Real.exp x = 1 := by rw [← Real.exp_add]; simp
  have hq : Real.exp (-x) ≤ 1/10^9 := by
    rw [h3] at h2
    nlinarith [mul_le_mul_of_nonneg_left h2 hq0.le]
  generalize Real.exp (-x) = q at hq0 hq
  have a1 : 1/(p+1) ≤ 1 := by rw [div_le_one (by linarith)]; linarith
  have a2 : 1 - p ≤ 1/(p+1) := by rw [le_div_iff₀ (by linarith)]; nlinarith
  have a3 : 1/(1+q) ≤ 1 := by rw [div_le_one (by linarith)]; linarith
  have a4 : 1 - q ≤ 1/(1+q) := by rw [le_div_iff₀ (by linarith)]; nlinarith
  rw [abs_le]; constructor <;> linarith

theorem key (x s : ℝ) (h : s = x) :
    |((1 : ℝ) / ((if (87.3365478515625 : ℝ) < x then (3330985 / 2 ^ 114 : ℝ) * Real.exp (((12102203 / 2 ^ 23 : ℝ) * (if (87.3365478515625 : ℝ) < x then (64 : ℝ) - x else -x)) * Real.log (2 : ℝ)) else Real.exp (((12102203 / 2 ^ 23 : ℝ) * (if (87.3365478515625 : ℝ) < x then (64 : ℝ) - x else -x)) * Real.log (2 : ℝ))) + (1 : ℝ))) - ((1 : ℝ) / ((1 : ℝ) + Real.exp (-s)))| ≤ (0.000000004 : ℝ) := by
  rw [h]
  have hl1 := Real.log_two_lt_d9
  have hl2 := Real.log_two_gt_d9
  norm_num at hl1 hl2
  have hε : (0.000000004 : ℝ) = 4/10^9 := by norm_num
  rw [hε]
  have hc : (12102203 / 2 ^ 23 : ℝ) = 12102203/8388608 := by norm_num
  by_cases hx : (87.3365478515625 : ℝ) < x
  · simp only [if_pos hx]
    have hx87 : (87 : ℝ) < x := by norm_num at hx; linarith
    have hlog : (0:ℝ) < Real.log 2 := by linarith
    have hc0 : (0:ℝ) < 12102203 / 2 ^ 23 := by norm_num
    have ha : (12102203 / 2 ^ 23 : ℝ) * ((64:ℝ) - x) * Real.log 2 ≤ 0 := by
      have e : (12102203 / 2 ^ 23 : ℝ) * ((64:ℝ) - x) * Real.log 2
          = -((12102203 / 2 ^ 23 : ℝ) * (x - 64) * Real.log 2) := by ring
      rw [e]
      exact neg_nonpos.mpr (le_of_lt (mul_pos (mul_pos hc0 (by linarith)) hlog))
    have hexp1 : Real.exp ((12102203 / 2 ^ 23 : ℝ) * ((64:ℝ) - x) * Real.log 2) ≤ 1 := by
      calc Real.exp ((12102203 / 2 ^ 23 : ℝ) * ((64:ℝ) - x) * Real.log 2) ≤ Real.exp 0 :=
            Real.exp_le_exp.mpr ha
        _ = 1 := Real.exp_zero
    apply overflow x _ hx87 (by positivity)
    calc (3330985 / 2 ^ 114 : ℝ) * Real.exp ((12102203 / 2 ^ 23 : ℝ) * ((64:ℝ) - x) * Real.log 2)
        ≤ (3330985 / 2 ^ 114 : ℝ) * 1 := mul_le_mul_of_nonneg_left hexp1 (by norm_num)
      _ ≤ 1/10^20 := by norm_num
  · simp only [if_neg hx]
    have e : ((12102203 / 2 ^ 23 : ℝ) * -x) * Real.log 2
        = -(((12102203 / 2 ^ 23 : ℝ) * Real.log 2) * x) := by ring
    rw [e]
    apply branch
    · rw [hc]; linarith
    · rw [hc]; linarith

theorem c_0 : VoltaChallenge.c_0 := by
  unfold VoltaChallenge.c_0
  intros
  rename_i x0 x1
  apply key
  simp only [x0]
  ring
theorem c_64 : VoltaChallenge.c_64 := by
  unfold VoltaChallenge.c_64
  intros
  rename_i x0 x1
  apply key
  simp only [x0]
  ring
theorem c_4096 : VoltaChallenge.c_4096 := by
  unfold VoltaChallenge.c_4096
  intros
  rename_i x0 x1
  apply key
  simp only [x0]
  ring

end VoltaProofs
