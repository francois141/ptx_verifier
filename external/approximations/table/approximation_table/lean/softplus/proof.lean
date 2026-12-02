import challenge

namespace VoltaProofs

def addL : List ℚ → List ℚ → List ℚ
  | [], q => q
  | a :: p, [] => a :: p
  | a :: p, b :: q => (a + b) :: addL p q

def mulLin (c : ℚ) : ℚ → List ℚ → List ℚ
  | prev, [] => [prev]
  | prev, b :: q => (c * b + prev) :: mulLin c b q

def shiftL (c : ℚ) : List ℚ → List ℚ
  | [] => []
  | a :: p => addL [a] (mulLin c 0 (shiftL c p))

def bnd (h : ℚ) : List ℚ → ℚ
  | [] => 0
  | a :: p => |a| + h * bnd h p

def chk (N : ℕ) (lo h ε : ℚ) (g : List ℚ) : Bool :=
  (List.range N).all fun i => decide (bnd h (shiftL (lo + (2 * (i : ℚ) + 1) * h) g) ≤ ε)

def gc : List ℚ :=
  [0, 0, 0, 5592380/16777216 - 1/3, -8388497/33554432 + 1/4, 13430027/67108864 - 1/5,
   -11196601/67108864 + 1/6, 9382229/67108864 - 1/7, -4076403/33554432 + 1/8,
   4726011/33554432 - 1/9, -8736807/67108864 + 1/10, -1/11, 1/12, -1/13, 1/14, -1/15, 1/16]

noncomputable def ev : List ℚ → ℝ → ℝ
  | [], _ => 0
  | a :: p, x => (a : ℝ) + x * ev p x

theorem ev_addL : ∀ (p q : List ℚ) (x : ℝ), ev (addL p q) x = ev p x + ev q x
  | [], q, x => by simp [addL, ev]
  | a :: p, [], x => by simp [addL, ev]
  | a :: p, b :: q, x => by
      simp only [addL, ev, ev_addL p q x]; push_cast; ring

theorem ev_mulLin (c : ℚ) : ∀ (prev : ℚ) (q : List ℚ) (s : ℝ),
    ev (mulLin c prev q) s = prev + ((c : ℝ) + s) * ev q s
  | prev, [], s => by simp [mulLin, ev]
  | prev, b :: q, s => by
      simp only [mulLin, ev, ev_mulLin c b q s]; push_cast; ring

theorem ev_shiftL (c : ℚ) : ∀ (p : List ℚ) (s : ℝ), ev (shiftL c p) s = ev p ((c : ℝ) + s)
  | [], s => by simp [shiftL, ev]
  | a :: p, s => by
      simp only [shiftL, ev_addL, ev_mulLin, ev_shiftL c p s, ev]; push_cast; ring

theorem bnd_nonneg (h : ℚ) (hh : 0 ≤ h) : ∀ p, 0 ≤ bnd h p
  | [] => by simp [bnd]
  | a :: p => by
      simp only [bnd]
      have := bnd_nonneg h hh p
      have := abs_nonneg a
      positivity

theorem ev_le (h : ℚ) (hh : 0 ≤ h) (s : ℝ) (hs : |s| ≤ h) : ∀ p, |ev p s| ≤ (bnd h p : ℝ)
  | [] => by simp [ev, bnd]
  | a :: p => by
      have ih := ev_le h hh s hs p
      have hb := bnd_nonneg h hh p
      simp only [ev, bnd]
      push_cast
      have hh' : (0 : ℝ) ≤ h := by exact_mod_cast hh
      calc |(a : ℝ) + s * ev p s| ≤ |(a : ℝ)| + |s| * |ev p s| := by
            rw [← abs_mul]; exact abs_add_le _ _
        _ ≤ |(a : ℝ)| + (h : ℝ) * (bnd h p : ℝ) := by
            have := mul_le_mul hs ih (abs_nonneg _) hh'
            linarith

theorem cover (lo h : ℝ) (hh : 0 < h) (t : ℝ) : ∀ N : ℕ, lo ≤ t →
    t ≤ lo + 2 * ((N : ℝ) + 1) * h → ∃ i < N + 1, |t - (lo + (2 * (i : ℝ) + 1) * h)| ≤ h
  | 0, h1, h2 => ⟨0, by omega, by
      rw [abs_le]; push_cast at *; constructor <;> linarith⟩
  | N + 1, h1, h2 => by
      by_cases ht : t ≤ lo + 2 * ((N : ℝ) + 1) * h
      · obtain ⟨i, hi, hh'⟩ := cover lo h hh t N h1 ht
        exact ⟨i, by omega, hh'⟩
      · refine ⟨N + 1, by omega, ?_⟩
        push_cast at *
        rw [abs_le]; constructor <;> linarith

theorem chk_ok : chk 34 (-34/100) (1/100) (1/100000000) gc = true := by decide +kernel

theorem gc_bound (t : ℝ) (h1 : -34/100 ≤ t) (h2 : t ≤ 34/100) :
    |ev gc t| ≤ 1/100000000 := by
  have hc := chk_ok
  obtain ⟨i, hi, hti⟩ := cover (-34/100) (1/100) (by norm_num) t 33 h1 (by norm_num; linarith)
  unfold chk at hc
  rw [List.all_eq_true] at hc
  have hq := of_decide_eq_true (hc i (List.mem_range.mpr hi))
  have hcr : (((-34/100 + (2 * (i : ℚ) + 1) * (1/100) : ℚ)) : ℝ)
      = (-34/100 + (2 * (i : ℝ) + 1) * (1/100)) := by push_cast; ring
  have key : ev gc t = ev (shiftL (-34/100 + (2 * (i : ℚ) + 1) * (1/100)) gc)
      (t - (((-34/100 + (2 * (i : ℚ) + 1) * (1/100) : ℚ)) : ℝ)) := by
    rw [ev_shiftL]; congr 1; ring
  rw [key]
  have hs : |t - (((-34/100 + (2 * (i : ℚ) + 1) * (1/100) : ℚ)) : ℝ)| ≤ ((1/100 : ℚ) : ℝ) := by
    rw [hcr]; push_cast; exact hti
  calc _ ≤ (bnd (1/100) (shiftL (-34/100 + (2 * (i : ℚ) + 1) * (1/100)) gc) : ℝ) :=
        ev_le _ (by norm_num) _ hs _
    _ ≤ ((1/100000000 : ℚ) : ℝ) := by exact_mod_cast hq
    _ = 1/100000000 := by norm_num

noncomputable def P (t : ℝ) : ℝ :=
  (((t * (((((((((((((((((-8736807 / 2 ^ 26 : ℝ) * t) + (4726011 / 2 ^ 25 : ℝ)) * t) + (-4076403 / 2 ^ 25 : ℝ)) * t) + (9382229 / 2 ^ 26 : ℝ)) * t) + (-11196601 / 2 ^ 26 : ℝ)) * t) + (13430027 / 2 ^ 26 : ℝ)) * t) + (-8388497 / 2 ^ 25 : ℝ)) * t) + (0.3333318233489990234375 : ℝ)) * t) + (-0.5 : ℝ))) * t) + t)

theorem gc_eq (t : ℝ) : ev gc t = P t + ∑ i ∈ Finset.range 16, (-t) ^ (i + 1) / (i + 1) := by
  simp only [gc, ev, Finset.sum_range_succ, Finset.sum_range_zero, P]
  push_cast
  ring

theorem poly_bound (t : ℝ) (h1 : -34/100 ≤ t) (h2 : t ≤ 34/100) :
    |P t - Real.log (1 + t)| ≤ 3/100000000 := by
  have ht : |t| ≤ 34/100 := abs_le.mpr ⟨by linarith, h2⟩
  have hlt : |-t| < 1 := by rw [abs_neg]; linarith
  have hT := Real.abs_log_sub_add_sum_range_le hlt 16
  rw [sub_neg_eq_add, abs_neg] at hT
  have hpow : |t| ^ (16 + 1) / (1 - |t|) ≤ (34/100 : ℝ) ^ 17 / (66/100) := by
    apply div_le_div₀ (by positivity) (pow_le_pow_left₀ (abs_nonneg _) ht _) (by norm_num)
      (by linarith)
  have hnum : (34/100 : ℝ) ^ 17 / (66/100) ≤ 2/100000000 := by norm_num
  have hg := gc_bound t h1 h2
  rw [gc_eq] at hg
  rw [abs_le] at hT hg ⊢
  constructor <;> linarith [hT.1, hT.2, hg.1, hg.2]

theorem sp_one (a b : ℝ) : Real.log (1 + Real.exp a) - Real.log (1 + Real.exp b) ≤ |a - b| := by
  have h1 : 1 + Real.exp a ≤ Real.exp |a - b| * (1 + Real.exp b) := by
    have e1 : 1 ≤ Real.exp |a - b| := Real.one_le_exp (abs_nonneg _)
    have e2 : Real.exp a ≤ Real.exp |a - b| * Real.exp b := by
      rw [← Real.exp_add]; apply Real.exp_le_exp.mpr; linarith [le_abs_self (a - b)]
    nlinarith [Real.exp_pos b]
  have := Real.log_le_log (by positivity) h1
  rw [Real.log_mul (by positivity) (by positivity), Real.log_exp] at this
  linarith

theorem softplus_lip (a b : ℝ) :
    |Real.log (1 + Real.exp a) - Real.log (1 + Real.exp b)| ≤ |a - b| := by
  rw [abs_le]; constructor
  · have := sp_one b a; rw [abs_sub_comm] at this; linarith
  · exact sp_one a b

theorem final (v0 : ℝ) (hv : |v0| ≤ 88) (X : ℝ) (n : ℤ) (t : ℝ)
    (hX : X = Real.exp (v0 * (12102203 / 2 ^ 23 : ℝ) * Real.log 2) + 1)
    (hn : n = ⌊Real.log (X / (11184811 / 2 ^ 24 : ℝ)) / Real.log 2⌋)
    (ht : t = X * Real.exp (-(n : ℝ) * Real.log 2) + -1) :
    |((8388608 : ℝ) * (n : ℝ) * (1 / 2 ^ 23 : ℝ) + 0) * (0.693147182464599609375 : ℝ) + P t
      - Real.log (1 + Real.exp v0)| ≤ (0.000002 : ℝ) := by
  have hL := Real.log_two_near_10
  rw [abs_le] at hL
  obtain ⟨hL1, hL2⟩ := hL
  have hLpos : 0 < Real.log 2 := Real.log_pos (by norm_num)
  set L := Real.log 2 with hLdef
  set y := v0 * (12102203 / 2 ^ 23 : ℝ) * L with hy
  set a : ℝ := (11184811 / 2 ^ 24 : ℝ) with ha
  have hapos : 0 < a := by rw [ha]; norm_num
  have hX1 : 1 < X := by rw [hX]; linarith [Real.exp_pos y]
  have hXpos : 0 < X := by linarith
  -- softplus part
  have hsp : |Real.log X - Real.log (1 + Real.exp v0)| ≤ |y - v0| := by
    rw [hX, add_comm (Real.exp y) 1]; exact softplus_lip y v0
  have hyv : |y - v0| ≤ 88 * (14/1000000000) := by
    have e : y - v0 = v0 * (12102203 / 2 ^ 23 * L - 1) := by rw [hy]; ring
    rw [e, abs_mul]
    have h2 : |12102203 / 2 ^ 23 * L - 1| ≤ 14/1000000000 := by
      rw [abs_le]; constructor <;> linarith
    exact mul_le_mul hv h2 (abs_nonneg _) (by norm_num)
  -- floor facts
  have hfl := Int.floor_le (Real.log (X / a) / L)
  have hfl2 := Int.lt_floor_add_one (Real.log (X / a) / L)
  rw [← hn] at hfl hfl2
  rw [Real.log_div hXpos.ne' hapos.ne'] at hfl hfl2
  rw [le_div_iff₀ hLpos] at hfl
  rw [div_lt_iff₀ hLpos] at hfl2
  -- log(1+t)
  have h1t : 1 + t = X * Real.exp (-(n : ℝ) * L) := by rw [ht]; ring
  have h1tpos : 0 < 1 + t := by rw [h1t]; positivity
  have hlog1t : Real.log (1 + t) = Real.log X + (-(n : ℝ) * L) := by
    rw [h1t, Real.log_mul hXpos.ne' (Real.exp_pos _).ne', Real.log_exp]
  have hlo : a ≤ 1 + t := by
    rw [← Real.log_le_log_iff hapos h1tpos, hlog1t]; linarith
  have hhi : 1 + t < 2 * a := by
    rw [← Real.log_lt_log_iff h1tpos (by positivity), hlog1t,
      Real.log_mul (by norm_num) hapos.ne']
    linarith
  have ht1 : -34/100 ≤ t := by rw [ha] at hlo; norm_num at hlo; linarith
  have ht2 : t ≤ 34/100 := by rw [ha] at hhi; norm_num at hhi; linarith
  have hpoly := poly_bound t ht1 ht2
  -- n range
  have hloga : Real.log a < 0 := Real.log_neg hapos (by rw [ha]; norm_num)
  have hloga2 : -L < Real.log a := by
    have : Real.log (1/2) < Real.log a := Real.log_lt_log (by norm_num) (by rw [ha]; norm_num)
    rw [one_div, Real.log_inv] at this; exact this
  have hlogX0 : 0 < Real.log X := Real.log_pos hX1
  have hXle : X ≤ 2 * Real.exp |y| := by
    rw [hX]
    have := Real.exp_le_exp.mpr (le_abs_self y)
    have := Real.one_le_exp (abs_nonneg y)
    linarith
  have hlogX : Real.log X ≤ L + |y| := by
    have := Real.log_le_log hXpos hXle
    rw [Real.log_mul (by norm_num) (Real.exp_pos _).ne', Real.log_exp] at this
    exact this
  have hyabs : |y| ≤ 88 * (12102203 / 2 ^ 23) * L := by
    rw [hy, abs_mul, abs_mul, abs_of_pos hLpos, abs_of_pos (by norm_num : (0:ℝ) < 12102203 / 2 ^ 23)]
    have := mul_le_mul_of_nonneg_right hv (le_of_lt (by positivity : (0:ℝ) < 12102203 / 2 ^ 23))
    exact mul_le_mul_of_nonneg_right this hLpos.le
  have hnL : (n : ℝ) * L < 129 * L := by
    have : 88 * (12102203 / 2 ^ 23) * L ≤ 127 * L := by
      apply mul_le_mul_of_nonneg_right (by norm_num) hLpos.le
    linarith
  have hn129 : (n : ℝ) < 129 := lt_of_mul_lt_mul_right hnL hLpos.le
  have hnm1 : (-1 : ℝ) < n := by
    have : 0 < ((n : ℝ) + 1) * L := by linarith
    have := pos_of_mul_pos_left this hLpos.le
    linarith
  have hnZ1 : (-1 : ℤ) < n := by exact_mod_cast hnm1
  have hnZ2 : n < (129 : ℤ) := by exact_mod_cast hn129
  have hn0 : (0 : ℝ) ≤ n := by exact_mod_cast (show (0 : ℤ) ≤ n by omega)
  have hn128 : (n : ℝ) ≤ 128 := by exact_mod_cast (show n ≤ (128 : ℤ) by omega)
  have hd1 : 0 ≤ (0.693147182464599609375 : ℝ) - L := by linarith
  have hd2 : (0.693147182464599609375 : ℝ) - L ≤ 21/10000000000 := by linarith
  have hA1 : 0 ≤ (n : ℝ) * ((0.693147182464599609375 : ℝ) - L) := mul_nonneg hn0 hd1
  have hA2 : (n : ℝ) * ((0.693147182464599609375 : ℝ) - L) ≤ 128 * (21/10000000000) :=
    mul_le_mul hn128 hd2 hd1 (by norm_num)
  have hC := le_trans hsp hyv
  rw [abs_le] at hC hpoly ⊢
  constructor <;> linarith [hC.1, hC.2, hpoly.1, hpoly.2]

theorem y_0 : VoltaChallenge.y_0 := by
  intro v0 v1 v2 hv
  dsimp only
  have hE := Real.exp_pos (v0 * (12102203 / 2 ^ 23 : ℝ) * Real.log (2 : ℝ))
  have hx0 : ¬ (Real.exp ((v0 * (12102203 / 2 ^ 23 : ℝ)) * Real.log (2 : ℝ)) + (1 : ℝ)
      < (1 / 2 ^ 126 : ℝ)) := by
    intro h
    have : (1 : ℝ) / 2 ^ 126 < 1 := by norm_num
    linarith
  have hne : ¬ (Real.exp ((v0 * (12102203 / 2 ^ 23 : ℝ)) * Real.log (2 : ℝ)) + (1 : ℝ) = 0) := by
    intro h; linarith
  have hge : Real.exp ((v0 * (12102203 / 2 ^ 23 : ℝ)) * Real.log (2 : ℝ)) + (1 : ℝ) ≥ 0 := by
    linarith
  simp only [if_neg hx0, if_neg hne, if_pos hge]
  exact final v0 hv _ _ _ rfl rfl rfl

end VoltaProofs
