import challenge

namespace VoltaProofs

open Real Set

def loop (u : ℚ) : ℕ → ℕ → ℚ → ℚ → ℚ → ℚ × ℚ × ℚ
  | 0, _, term, sE, sI => (sE, sI, term)
  | n+1, k, term, sE, sI => loop u n (k+1) (term * (-u) / (k+1)) (sE + term) (sI + term / (2*k+1))

def addL : List ℚ → List ℚ → List ℚ
  | [], q => q
  | a :: p, [] => a :: p
  | a :: p, b :: q => (a + b) :: addL p q

def smul (c : ℚ) (l : List ℚ) : List ℚ := l.map (fun a => c * a)

def shiftL (c : ℚ) : List ℚ → List ℚ
  | [] => []
  | a :: l => addL [a] (addL (smul c (shiftL c l)) (0 :: shiftL c l))

def absEv : List ℚ → ℚ → ℚ
  | [], _ => 0
  | a :: l, r => |a| + r * absEv l r

def qa1 : ℚ := 4275331 / 2 ^ 24
def qa2 : ℚ := -4773063 / 2 ^ 24
def qa3 : ℚ := 11923683 / 2 ^ 23
def qa4 : ℚ := -12189923 / 2 ^ 23
def qa5 : ℚ := 10614054203033447265625 / 10 ^ 22
def qp : ℚ := 10992133 / 2 ^ 25

def Pq (t : ℚ) : ℚ := t * (t * (t * (t * (t * qa5 + qa4) + qa3) + qa2) + qa1)

def Gl : List ℚ :=
  [2/qp*qa1, 2/qp*(qa2-qa1), 2/qp*(qa3-qa2) + qp*qa1, 2/qp*(qa4-qa3) + qp*2*qa2,
   2/qp*(qa5-qa4) + qp*3*qa3, -2/qp*qa5 + qp*4*qa4, qp*5*qa5]

def sLo : ℚ := 177245385090551 / 10^14
def sHi : ℚ := 177245385090552 / 10^14
def kLo : ℚ := 2 / sHi
def kHi : ℚ := 2 / sLo

def Hl : List ℚ := addL Gl [-kHi]

def Bm : ℚ := 37 / 10^8

def chkPt (a b : ℚ) (n : ℕ) : Bool :=
  let r := loop (a * a) n 0 1 0 0
  let T := 1 / (a * qp + 1)
  let Tb := 1 / (b * qp + 1)
  let M := (r.1 + r.2.2) * (absEv (shiftL ((T + Tb) / 2) Hl) ((T - Tb) / 2) + (kHi - kLo))
  decide (0 ≤ Pq T) && decide (0 ≤ a * r.2.1) && decide (Tb ≤ T) &&
    decide (b * ((1 - Pq T * r.1 - kLo * (a * r.2.1)) + M * (b - a)) ≤ Bm) &&
    decide (b * (-(1 - Pq T * (r.1 + r.2.2) - kHi * (a * (r.2.1 + r.2.2 / (2 * n + 1)))) + M * (b - a)) ≤ Bm)

def chk (i : ℕ) : Bool := chkPt ((i : ℚ) / 100) (((i : ℚ) + 1) / 100) (2 * (i * i / 6000 + 16))

theorem chk_all : (List.range 500).all chk = true := by decide +kernel

/-! ## list polynomials -/

noncomputable def ev : List ℚ → ℝ → ℝ
  | [], _ => 0
  | a :: l, x => (a : ℝ) + x * ev l x

lemma ev_addL : ∀ (p q : List ℚ) (x : ℝ), ev (addL p q) x = ev p x + ev q x
  | [], q, x => by simp [addL, ev]
  | a :: p, [], x => by simp [addL, ev]
  | a :: p, b :: q, x => by simp only [addL, ev, ev_addL p q x]; push_cast; ring

lemma ev_smul (c : ℚ) : ∀ (l : List ℚ) (x : ℝ), ev (smul c l) x = c * ev l x
  | [], x => by simp [smul, ev]
  | a :: l, x => by
      have := ev_smul c l x
      simp only [smul, List.map_cons, ev] at this ⊢
      rw [this]; push_cast; ring

lemma ev_shift (c : ℚ) : ∀ (l : List ℚ) (u : ℝ), ev (shiftL c l) u = ev l (c + u)
  | [], u => by simp [shiftL, ev]
  | a :: l, u => by
      rw [shiftL, ev_addL, ev_addL, ev_smul]
      simp only [ev]
      rw [ev_shift c l u]
      push_cast; ring

lemma absEv_nonneg {r : ℚ} (hr : 0 ≤ r) : ∀ l : List ℚ, 0 ≤ absEv l r
  | [] => by simp [absEv]
  | a :: l => by
      simp only [absEv]
      have := absEv_nonneg hr l
      positivity

lemma ev_le_absEv {r : ℚ} (hr : 0 ≤ r) {u : ℝ} (hu : |u| ≤ r) :
    ∀ l : List ℚ, |ev l u| ≤ (absEv l r : ℝ)
  | [] => by simp [ev, absEv]
  | a :: l => by
      have ih := ev_le_absEv hr hu l
      have hr' : (0:ℝ) ≤ r := by exact_mod_cast hr
      simp only [ev, absEv]
      push_cast
      calc |(a:ℝ) + u * ev l u| ≤ |(a:ℝ)| + |u| * |ev l u| := by
            rw [← abs_mul]; exact abs_add_le _ _
        _ ≤ |(a:ℝ)| + (r:ℝ) * (absEv l r : ℝ) := by gcongr

/-! ## series -/

def eS (u : ℚ) (n : ℕ) : ℚ := ∑ j ∈ Finset.range n, (-u) ^ j / (j.factorial : ℚ)
def iS (u : ℚ) (n : ℕ) : ℚ := ∑ j ∈ Finset.range n, (-u) ^ j / (j.factorial : ℚ) / (2 * j + 1)

lemma loop_eq (u : ℚ) : ∀ (n k : ℕ), loop u n k ((-u) ^ k / k.factorial) (eS u k) (iS u k) =
    (eS u (k + n), iS u (k + n), (-u) ^ (k + n) / (k + n).factorial)
  | 0, k => by simp [loop]
  | n+1, k => by
      rw [loop]
      have h1 : (-u) ^ k / (k.factorial : ℚ) * (-u) / ((k : ℚ) + 1) =
          (-u) ^ (k + 1) / ((k + 1).factorial : ℚ) := by
        rw [Nat.factorial_succ]; push_cast; field_simp; ring
      have h2 : eS u k + (-u) ^ k / (k.factorial : ℚ) = eS u (k + 1) := by
        simp [eS, Finset.sum_range_succ]
      have h3 : iS u k + (-u) ^ k / (k.factorial : ℚ) / (2 * (k : ℚ) + 1) = iS u (k + 1) := by
        simp [iS, Finset.sum_range_succ]
      rw [h1, h2, h3, loop_eq u n (k + 1)]
      simp only [show k + 1 + n = k + (n + 1) by ring]

lemma loop_eq0 (u : ℚ) (n : ℕ) : loop u n 0 1 0 0 = (eS u n, iS u n, (-u) ^ n / n.factorial) := by
  have := loop_eq u n 0
  simp only [pow_zero, Nat.factorial_zero, Nat.cast_one, div_one, zero_add] at this
  rw [← this]; simp [eS, iS]

noncomputable def SR (u : ℝ) (n : ℕ) : ℝ := ∑ j ∈ Finset.range n, (-u) ^ j / (j.factorial : ℝ)

lemma SR_succ (u : ℝ) (n : ℕ) : SR u (n + 1) = SR u n + (-u) ^ n / (n.factorial : ℝ) := by
  simp [SR, Finset.sum_range_succ]

lemma hasDerivAt_SR (n : ℕ) (u : ℝ) : HasDerivAt (fun u => SR u (n + 1)) (-SR u n) u := by
  induction n with
  | zero =>
    have e : (fun u : ℝ => SR u (0 + 1)) = fun _ => 1 := by funext u; simp [SR]
    have h0 : SR u 0 = 0 := by simp [SR]
    rw [e, h0, neg_zero]; exact hasDerivAt_const u (1:ℝ)
  | succ n ih =>
    have e : (fun u => SR u (n + 1 + 1)) =
        fun u => SR u (n + 1) + (-u) ^ (n + 1) / ((n + 1).factorial : ℝ) := by
      funext u; simp [SR, Finset.sum_range_succ]
    rw [e]
    have h2 := ((hasDerivAt_id' u).neg.pow (n + 1)).div_const ((n + 1).factorial : ℝ)
    refine (ih.add h2).congr_deriv ?_
    simp only [SR, Finset.sum_range_succ, Nat.factorial_succ, Nat.add_sub_cancel, Pi.neg_apply]
    push_cast
    field_simp
    ring

lemma alt (n : ℕ) : ∀ u : ℝ, 0 ≤ u → 0 ≤ (-1:ℝ) ^ n * (exp (-u) - SR u n) := by
  induction n with
  | zero => intro u _; simp [SR]; positivity
  | succ n ih =>
    intro u hu
    let g : ℝ → ℝ := fun u => (-1:ℝ) ^ (n + 1) * (exp (-u) - SR u (n + 1))
    have hg : ∀ x, HasDerivAt g ((-1:ℝ) ^ n * (exp (-x) - SR x n)) x := by
      intro x
      have h1 := (((hasDerivAt_id' x).neg.exp).sub (hasDerivAt_SR n x)).const_mul ((-1:ℝ) ^ (n + 1))
      exact h1.congr_deriv (by simp only [Pi.neg_apply]; ring)
    have mono : MonotoneOn g (Set.Ici 0) := by
      apply monotoneOn_of_hasDerivWithinAt_nonneg (convex_Ici 0)
      · exact fun x _ => (hg x).continuousAt.continuousWithinAt
      · intro x _; exact (hg x).hasDerivWithinAt
      · intro x hx; rw [interior_Ici] at hx; exact ih x (le_of_lt hx)
    have h0 : g 0 = 0 := by simp [g, SR, Finset.sum_range_succ']
    have := mono (Set.self_mem_Ici) (show u ∈ Set.Ici 0 from hu) hu
    rw [h0] at this
    exact this

lemma exp_lo {n : ℕ} (hn : Even n) {u : ℝ} (hu : 0 ≤ u) : SR u n ≤ exp (-u) := by
  have := alt n u hu; rw [hn.neg_one_pow, one_mul] at this; linarith

lemma exp_hi {n : ℕ} (hn : Even n) {u : ℝ} (hu : 0 ≤ u) : exp (-u) ≤ SR u (n + 1) := by
  have := alt (n + 1) u hu; rw [(hn.add_one).neg_one_pow] at this; linarith

lemma int_SR (x : ℝ) (n : ℕ) : ∫ t in (0:ℝ)..x, SR (t ^ 2) n =
    x * ∑ j ∈ Finset.range n, (-x ^ 2) ^ j / (j.factorial : ℝ) / (2 * j + 1) := by
  unfold SR
  rw [intervalIntegral.integral_finset_sum (fun j _ => by apply Continuous.intervalIntegrable; fun_prop)]
  rw [Finset.mul_sum]
  apply Finset.sum_congr rfl
  intro j _
  have e : (fun t : ℝ => (-(t ^ 2)) ^ j / (j.factorial : ℝ)) =
      fun t => ((-1) ^ j / (j.factorial : ℝ)) * t ^ (2 * j) := by
    funext t; rw [neg_pow, pow_mul]; ring
  rw [e, intervalIntegral.integral_const_mul, integral_pow]
  have hz : (0:ℝ) ^ (2 * j + 1) = 0 := zero_pow (by omega)
  rw [hz, neg_pow (x ^ 2) j, pow_succ, pow_mul]
  push_cast
  field_simp
  ring

lemma int_bounds {n : ℕ} (hn : Even n) {x : ℝ} (hx : 0 ≤ x) :
    x * ∑ j ∈ Finset.range n, (-x ^ 2) ^ j / (j.factorial : ℝ) / (2 * j + 1) ≤
      ∫ t in (0:ℝ)..x, exp (-t ^ 2) ∧
    ∫ t in (0:ℝ)..x, exp (-t ^ 2) ≤
      x * ∑ j ∈ Finset.range (n + 1), (-x ^ 2) ^ j / (j.factorial : ℝ) / (2 * j + 1) := by
  rw [← int_SR, ← int_SR]
  have hc : ∀ m, IntervalIntegrable (fun t : ℝ => SR (t ^ 2) m) MeasureTheory.volume 0 x := by
    intro m; apply Continuous.intervalIntegrable; unfold SR; fun_prop
  have he : IntervalIntegrable (fun t : ℝ => exp (-t ^ 2)) MeasureTheory.volume 0 x := by
    apply Continuous.intervalIntegrable; fun_prop
  constructor
  · exact intervalIntegral.integral_mono_on hx (hc n) he (fun t _ => exp_lo hn (sq_nonneg t))
  · exact intervalIntegral.integral_mono_on hx he (hc (n + 1)) (fun t _ => exp_hi hn (sq_nonneg t))

/-! ## the function -/

noncomputable def Pr (t : ℝ) : ℝ := t * ((t * ((t * ((t * ((t * (1.0614054203033447265625 : ℝ)) + (-12189923 / 2 ^ 23 : ℝ))) + (11923683 / 2 ^ 23 : ℝ))) + (-4773063 / 2 ^ 24 : ℝ))) + (4275331 / 2 ^ 24 : ℝ))

noncomputable def dPr (t : ℝ) : ℝ := (4275331 / 2 ^ 24 : ℝ) + 2 * (-4773063 / 2 ^ 24 : ℝ) * t +
  3 * (11923683 / 2 ^ 23 : ℝ) * t ^ 2 + 4 * (-12189923 / 2 ^ 23 : ℝ) * t ^ 3 +
  5 * (1.0614054203033447265625 : ℝ) * t ^ 4

noncomputable def tR (y : ℝ) : ℝ := 1 / (y * (10992133 / 2 ^ 25 : ℝ) + 1)

noncomputable def Ef (y : ℝ) : ℝ := 1 - Pr (tR y) * exp (-y ^ 2) - VoltaChallenge.erf y

lemma Pr_cast (q : ℚ) : Pr (q : ℝ) = ((Pq q : ℚ) : ℝ) := by
  simp only [Pr, Pq, qa1, qa2, qa3, qa4, qa5]; push_cast; ring

lemma tR_cast (q : ℚ) : tR (q : ℝ) = ((1 / (q * qp + 1) : ℚ) : ℝ) := by
  simp only [tR, qp]; push_cast; ring

lemma hasDerivAt_Pr (t : ℝ) : HasDerivAt Pr (dPr t) t := by
  have e : Pr = fun t => (1.0614054203033447265625:ℝ) * t ^ 5 + (-12189923 / 2 ^ 23 : ℝ) * t ^ 4 +
      (11923683 / 2 ^ 23 : ℝ) * t ^ 3 + (-4773063 / 2 ^ 24 : ℝ) * t ^ 2 + (4275331 / 2 ^ 24 : ℝ) * t := by
    funext t; simp only [Pr]; ring
  rw [e]
  have := (((((hasDerivAt_pow 5 t).const_mul (1.0614054203033447265625:ℝ)).add
    ((hasDerivAt_pow 4 t).const_mul (-12189923 / 2 ^ 23 : ℝ))).add
    ((hasDerivAt_pow 3 t).const_mul (11923683 / 2 ^ 23 : ℝ))).add
    ((hasDerivAt_pow 2 t).const_mul (-4773063 / 2 ^ 24 : ℝ))).add
    ((hasDerivAt_id' t).const_mul (4275331 / 2 ^ 24 : ℝ))
  refine this.congr_deriv ?_
  simp only [dPr]; norm_num; ring

lemma den_ne {y : ℝ} (hy : 0 ≤ y) : y * (10992133 / 2 ^ 25 : ℝ) + 1 ≠ 0 := by
  have : 0 ≤ y * (10992133 / 2 ^ 25 : ℝ) := mul_nonneg hy (by norm_num)
  linarith

lemma key (y : ℝ) (hy : 0 ≤ y) :
    dPr (tR y) * ((10992133 / 2 ^ 25 : ℝ) / (y * (10992133 / 2 ^ 25 : ℝ) + 1) ^ 2) +
      2 * y * Pr (tR y) = ev Gl (tR y) := by
  have hd := den_ne hy
  simp only [dPr, Pr, tR, ev, Gl, qa1, qa2, qa3, qa4, qa5, qp]
  push_cast
  field_simp
  ring

lemma hasDerivAt_Ef (y : ℝ) (hy : 0 ≤ y) :
    HasDerivAt Ef (exp (-y ^ 2) * (ev Gl (tR y) - 2 / √π)) y := by
  have hd := den_ne hy
  have hT : HasDerivAt tR (-(1 * (10992133 / 2 ^ 25 : ℝ)) / (y * (10992133 / 2 ^ 25 : ℝ) + 1) ^ 2) y := by
    have := (((hasDerivAt_id' y).mul_const (10992133 / 2 ^ 25 : ℝ)).add_const 1).inv hd
    have e : tR = fun y => (y * (10992133 / 2 ^ 25 : ℝ) + 1)⁻¹ := by funext y; simp [tR]
    rw [e]; exact this
  have hPT := (hasDerivAt_Pr (tR y)).comp y hT
  have hX := hPT.mul (((hasDerivAt_pow 2 y).neg).exp)
  have hI := (((by fun_prop : Continuous fun t : ℝ => exp (-t ^ 2)).integral_hasStrictDerivAt
    0 y).hasDerivAt).const_mul (2 / √π)
  have h := ((hasDerivAt_const y (1:ℝ)).sub hX).sub hI
  have e : Ef = fun y => 1 - (Pr ∘ tR) y * exp (-y ^ 2) -
      2 / √π * ∫ t in (0:ℝ)..y, exp (-t ^ 2) := by
    funext y; rfl
  rw [e]
  refine h.congr_deriv ?_
  rw [← key y hy]
  norm_num
  ring

/-! ## segments -/

lemma seg_bound {a b Ehi Elo M B : ℝ} (ha : 0 ≤ a) (hab : a ≤ b)
    (hE1 : Ef a ≤ Ehi) (hE2 : Elo ≤ Ef a)
    (hM : ∀ y ∈ Icc a b, |exp (-y ^ 2) * (ev Gl (tR y) - 2 / √π)| ≤ M)
    (h1 : b * (Ehi + M * (b - a)) ≤ B) (h2 : b * (-Elo + M * (b - a)) ≤ B) :
    ∀ y ∈ Icc a b, y * |Ef y| ≤ B := by
  intro y hy
  have hder : ∀ x ∈ Icc a b,
      HasDerivWithinAt Ef (exp (-x ^ 2) * (ev Gl (tR x) - 2 / √π)) (Icc a b) x :=
    fun x hx => (hasDerivAt_Ef x (le_trans ha hx.1)).hasDerivWithinAt
  have hmv := norm_image_sub_le_of_norm_deriv_le_segment' hder
    (fun x hx => by rw [Real.norm_eq_abs]; exact hM x (Ico_subset_Icc_self hx)) y hy
  rw [Real.norm_eq_abs] at hmv
  have hM0 : 0 ≤ M := le_trans (abs_nonneg _) (hM a ⟨le_refl a, hab⟩)
  have hEy : |Ef y| ≤ |Ef a| + M * (b - a) := by
    have : M * (y - a) ≤ M * (b - a) := mul_le_mul_of_nonneg_left (by linarith [hy.2]) hM0
    have := abs_sub_abs_le_abs_sub (Ef y) (Ef a)
    linarith
  have hb0 : 0 ≤ b := le_trans ha hab
  calc y * |Ef y| ≤ b * (|Ef a| + M * (b - a)) := mul_le_mul hy.2 hEy (abs_nonneg _) hb0
    _ ≤ B := by
      rcases abs_cases (Ef a) with ⟨h, _⟩ | ⟨h, _⟩
      · rw [h]; exact le_trans (mul_le_mul_of_nonneg_left (by linarith) hb0) h1
      · rw [h]; exact le_trans (mul_le_mul_of_nonneg_left (by linarith) hb0) h2

lemma kap : ((kLo : ℚ) : ℝ) ≤ 2 / √π ∧ 2 / √π ≤ ((kHi : ℚ) : ℝ) := by
  have hpi1 := Real.pi_gt_d20
  have hpi2 := Real.pi_lt_d20
  have hs1 : ((sLo : ℚ) : ℝ) ≤ √π := by
    rw [Real.le_sqrt (by simp only [sLo]; push_cast; norm_num) Real.pi_pos.le]
    simp only [sLo]; push_cast; norm_num at hpi1 ⊢; linarith
  have hs2 : √π ≤ ((sHi : ℚ) : ℝ) := by
    have h0 : (0:ℝ) ≤ ((sHi : ℚ) : ℝ) := by simp only [sHi]; push_cast; norm_num
    rw [← Real.sqrt_sq h0]
    apply Real.sqrt_le_sqrt
    simp only [sHi]; push_cast; norm_num at hpi2 ⊢; linarith
  have hsp : 0 < √π := Real.sqrt_pos.mpr Real.pi_pos
  have hl : (0:ℝ) < ((sLo : ℚ) : ℝ) := by simp only [sLo]; push_cast; norm_num
  constructor
  · simp only [kLo]; push_cast; gcongr
  · simp only [kHi]; push_cast; gcongr

lemma eS_cast (u : ℚ) (n : ℕ) : ((eS u n : ℚ) : ℝ) = SR (u : ℝ) n := by
  simp [eS, SR]

lemma iS_cast (u : ℚ) (n : ℕ) : ((iS u n : ℚ) : ℝ) =
    ∑ j ∈ Finset.range n, (-(u:ℝ)) ^ j / (j.factorial : ℝ) / (2 * j + 1) := by
  simp [iS]

lemma tR_anti {x y : ℝ} (hx : 0 ≤ x) (hxy : x ≤ y) : tR y ≤ tR x := by
  unfold tR
  have h1 : 0 ≤ x * (10992133 / 2 ^ 25 : ℝ) := mul_nonneg hx (by norm_num)
  have h2 : x * (10992133 / 2 ^ 25 : ℝ) ≤ y * (10992133 / 2 ^ 25 : ℝ) :=
    mul_le_mul_of_nonneg_right hxy (by norm_num)
  apply one_div_le_one_div_of_le <;> linarith

lemma tR_mem {y : ℝ} (hy : 0 ≤ y) : 0 ≤ tR y ∧ tR y ≤ 1 := by
  unfold tR
  have : 0 ≤ y * (10992133 / 2 ^ 25 : ℝ) := mul_nonneg hy (by norm_num)
  constructor
  · exact div_nonneg zero_le_one (by linarith)
  · rw [div_le_one (by linarith)]; linarith

lemma ev_Hl (x : ℝ) : ev Hl x = ev Gl x - (kHi : ℝ) := by
  simp only [Hl, ev_addL, ev]; push_cast; ring

lemma deriv_part (a b : ℚ) (ha' : (0:ℝ) ≤ a) (hT : 1 / (b * qp + 1) ≤ 1 / (a * qp + 1))
    (E : ℚ) (he2 : exp (-(a:ℝ) ^ 2) ≤ (E : ℝ)) :
    ∀ y ∈ Icc (a:ℝ) b, |exp (-y ^ 2) * (ev Gl (tR y) - 2 / √π)| ≤
      ((E * (absEv (shiftL ((1 / (a * qp + 1) + 1 / (b * qp + 1)) / 2) Hl)
        ((1 / (a * qp + 1) - 1 / (b * qp + 1)) / 2) + (kHi - kLo)) : ℚ) : ℝ) := by
  obtain ⟨hk1, hk2⟩ := kap
  set C : ℚ := (1 / (a * qp + 1) + 1 / (b * qp + 1)) / 2 with hC
  set R : ℚ := (1 / (a * qp + 1) - 1 / (b * qp + 1)) / 2 with hR
  set A : ℚ := absEv (shiftL C Hl) R with hA
  intro y hy
  have hy0 : 0 ≤ y := ha'.trans hy.1
  have ht1 : tR y ≤ ((1 / (a * qp + 1) : ℚ) : ℝ) := by rw [← tR_cast]; exact tR_anti ha' hy.1
  have ht2 : ((1 / (b * qp + 1) : ℚ) : ℝ) ≤ tR y := by rw [← tR_cast]; exact tR_anti hy0 hy.2
  have hr : (0:ℚ) ≤ R := by rw [hR]; linarith
  have hCr : (C : ℝ) = (((1 / (a * qp + 1) : ℚ) : ℝ) + ((1 / (b * qp + 1) : ℚ) : ℝ)) / 2 := by
    rw [hC]; push_cast; ring
  have hRr : (R : ℝ) = (((1 / (a * qp + 1) : ℚ) : ℝ) - ((1 / (b * qp + 1) : ℚ) : ℝ)) / 2 := by
    rw [hR]; push_cast; ring
  have hu : |tR y - (C : ℝ)| ≤ (R : ℝ) := by
    rw [abs_le, hCr, hRr]
    constructor <;> linarith
  have hev := ev_le_absEv hr hu (shiftL C Hl)
  have e : (C : ℝ) + (tR y - (C : ℝ)) = tR y := by ring
  rw [ev_shift, e, ev_Hl] at hev
  have hexpy : exp (-y ^ 2) ≤ exp (-(a:ℝ) ^ 2) := by
    apply exp_le_exp.mpr
    have : (a:ℝ) ^ 2 ≤ y ^ 2 := by nlinarith [hy.1]
    linarith
  have hX : |ev Gl (tR y) - 2 / √π| ≤ (A : ℝ) + (((kHi:ℚ):ℝ) - ((kLo:ℚ):ℝ)) := by
    have t : |ev Gl (tR y) - 2 / √π| ≤ |ev Gl (tR y) - ((kHi:ℚ):ℝ)| + |((kHi:ℚ):ℝ) - 2 / √π| := by
      calc |ev Gl (tR y) - 2 / √π| = |(ev Gl (tR y) - ((kHi:ℚ):ℝ)) + (((kHi:ℚ):ℝ) - 2 / √π)| := by
            congr 1; ring
        _ ≤ _ := abs_add_le _ _
    rw [abs_of_nonneg (by linarith : (0:ℝ) ≤ ((kHi:ℚ):ℝ) - 2 / √π)] at t
    linarith
  rw [abs_mul, abs_of_pos (exp_pos _)]
  have hpos : (0:ℝ) ≤ (E : ℝ) := (exp_pos _).le.trans he2
  have := mul_le_mul (hexpy.trans he2) hX (abs_nonneg _) hpos
  push_cast
  linarith

set_option maxHeartbeats 400000 in
lemma chkPt_sound (a b : ℚ) (n : ℕ) (hn : Even n) (ha : 0 ≤ a) (hab : a ≤ b)
    (h : chkPt a b n = true) : ∀ y ∈ Icc (a:ℝ) b, y * |Ef y| ≤ ((Bm : ℚ) : ℝ) := by
  unfold chkPt at h
  simp only [loop_eq0, Bool.and_eq_true, decide_eq_true_eq] at h
  obtain ⟨⟨⟨⟨hP, hJ⟩, hT⟩, h1⟩, h2⟩ := h
  have ha' : (0:ℝ) ≤ a := by exact_mod_cast ha
  have hab' : (a:ℝ) ≤ b := by exact_mod_cast hab
  obtain ⟨hk1, hk2⟩ := kap
  have hsq : ((a * a : ℚ) : ℝ) = (a:ℝ) ^ 2 := by push_cast; ring
  have he1 : ((eS (a*a) n : ℚ) : ℝ) ≤ exp (-(a:ℝ) ^ 2) := by
    rw [eS_cast, hsq]; exact exp_lo hn (sq_nonneg _)
  have he2 : exp (-(a:ℝ) ^ 2) ≤ ((eS (a*a) n + (-(a*a)) ^ n / (n.factorial : ℚ) : ℚ) : ℝ) := by
    refine (exp_hi hn (sq_nonneg (a:ℝ))).trans (le_of_eq ?_)
    rw [SR_succ, ← hsq, ← eS_cast]; push_cast; ring
  obtain ⟨hJ1, hJ2⟩ := int_bounds hn ha'
  have hJ1' : ((a * iS (a*a) n : ℚ) : ℝ) ≤ ∫ t in (0:ℝ)..(a:ℝ), exp (-t ^ 2) := by
    refine le_trans (le_of_eq ?_) hJ1
    rw [Rat.cast_mul, iS_cast, hsq]
  have hJ2' : ∫ t in (0:ℝ)..(a:ℝ), exp (-t ^ 2) ≤
      ((a * (iS (a*a) n + (-(a*a)) ^ n / (n.factorial : ℚ) / (2 * n + 1)) : ℚ) : ℝ) := by
    refine hJ2.trans (le_of_eq ?_)
    rw [Finset.sum_range_succ, ← hsq, ← iS_cast]; push_cast; ring
  have hEf : Ef a = 1 - ((Pq (1 / (a * qp + 1)) : ℚ) : ℝ) * exp (-(a:ℝ)^2) -
      2 / √π * ∫ t in (0:ℝ)..(a:ℝ), exp (-t ^ 2) := by
    rw [Ef, tR_cast, Pr_cast]; rfl
  have hPr : (0:ℝ) ≤ ((Pq (1 / (a * qp + 1)) : ℚ) : ℝ) := by exact_mod_cast hP
  have hJr : (0:ℝ) ≤ ((a * iS (a*a) n : ℚ) : ℝ) := by exact_mod_cast hJ
  have hkpos : (0:ℝ) ≤ 2 / √π := by positivity
  have hJ0 : 0 ≤ ∫ t in (0:ℝ)..(a:ℝ), exp (-t ^ 2) := le_trans hJr hJ1'
  have hkH : (0:ℝ) ≤ ((kHi:ℚ):ℝ) := hkpos.trans hk2
  have h1r := (Rat.cast_le (K := ℝ)).mpr h1
  have h2r := (Rat.cast_le (K := ℝ)).mpr h2
  refine seg_bound
    (Ehi := ((1 - Pq (1 / (a * qp + 1)) * eS (a*a) n - kLo * (a * iS (a*a) n) : ℚ) : ℝ))
    (Elo := ((1 - Pq (1 / (a * qp + 1)) * (eS (a*a) n + (-(a*a)) ^ n / (n.factorial : ℚ)) -
      kHi * (a * (iS (a*a) n + (-(a*a)) ^ n / (n.factorial : ℚ) / (2 * n + 1))) : ℚ) : ℝ))
    (M := (((eS (a*a) n + (-(a*a)) ^ n / (n.factorial : ℚ)) *
      (absEv (shiftL ((1 / (a * qp + 1) + 1 / (b * qp + 1)) / 2) Hl)
        ((1 / (a * qp + 1) - 1 / (b * qp + 1)) / 2) + (kHi - kLo)) : ℚ) : ℝ))
    ha' hab' ?_ ?_ (deriv_part a b ha' hT _ he2) ?_ ?_
  · rw [hEf]
    have m1 := mul_le_mul_of_nonneg_left he1 hPr
    have m2 := mul_le_mul hk1 hJ1' hJr hkpos
    push_cast at m1 m2 ⊢
    linarith
  · rw [hEf]
    have m1 := mul_le_mul_of_nonneg_left he2 hPr
    have m2 := mul_le_mul hk2 hJ2' hJ0 hkH
    push_cast at m1 m2 ⊢
    linarith
  · push_cast at h1r ⊢; linarith
  · push_cast at h2r ⊢; linarith

lemma main_bound (y : ℝ) (h0 : 0 ≤ y) (h5 : y ≤ 5) : y * |Ef y| ≤ 37 / 10 ^ 8 := by
  have hB : ((Bm : ℚ) : ℝ) = 37 / 10 ^ 8 := by simp only [Bm]; push_cast; ring
  rw [← hB]
  have hy100 : 0 ≤ y * 100 := by linarith
  obtain ⟨i, hi, hlo, hhi⟩ : ∃ i : ℕ, i < 500 ∧ (i:ℝ) / 100 ≤ y ∧ y ≤ ((i:ℝ) + 1) / 100 := by
    by_cases hc : ⌊y * 100⌋₊ ≤ 499
    · refine ⟨⌊y * 100⌋₊, by omega, ?_, ?_⟩
      · have := Nat.floor_le hy100
        rw [div_le_iff₀ (by norm_num)]; linarith
      · have := Nat.lt_floor_add_one (y * 100)
        rw [le_div_iff₀ (by norm_num)]; linarith
    · refine ⟨499, by norm_num, ?_, ?_⟩
      · have h500 : 500 ≤ ⌊y * 100⌋₊ := by omega
        have h500' : (500:ℝ) ≤ ⌊y * 100⌋₊ := by exact_mod_cast h500
        have := Nat.floor_le hy100
        rw [div_le_iff₀ (by norm_num)]; push_cast; linarith
      · push_cast; linarith
  have hc : chk i = true := List.all_eq_true.mp chk_all i (List.mem_range.mpr hi)
  have hc' : chkPt ((i : ℚ) / 100) (((i : ℚ) + 1) / 100) (2 * (i * i / 6000 + 16)) = true := hc
  have hab : (i : ℚ) / 100 ≤ ((i : ℚ) + 1) / 100 := by linarith
  have hi0 : (0 : ℚ) ≤ (i : ℚ) / 100 := by positivity
  have hmem : y ∈ Icc (((i : ℚ) / 100 : ℚ) : ℝ) ((((i : ℚ) + 1) / 100 : ℚ) : ℝ) := by
    constructor
    · push_cast; exact hlo
    · push_cast; exact hhi
  exact chkPt_sound _ _ (2 * (i * i / 6000 + 16)) (even_two_mul _) hi0 hab hc' y hmem

/-! ## perturbations and tail -/

lemma Pr_abs {t : ℝ} (h0 : 0 ≤ t) (h1 : t ≤ 1) : |Pr t| ≤ 1.4 := by
  have step : ∀ {s lo hi : ℝ}, lo ≤ s → s ≤ hi → lo ≤ 0 → 0 ≤ hi → lo ≤ t * s ∧ t * s ≤ hi := by
    intro s lo hi hl hh hl0 hh0
    constructor
    · nlinarith [mul_nonneg h0 (sub_nonneg.2 hl), mul_nonneg (sub_nonneg.2 h1) (neg_nonneg.2 hl0)]
    · nlinarith [mul_nonneg h0 (sub_nonneg.2 hh), mul_nonneg (sub_nonneg.2 h1) hh0]
  unfold Pr
  set s1 := t * (1.0614054203033447265625 : ℝ) + (-12189923 / 2 ^ 23 : ℝ) with hs1
  have b1l : (-1.46:ℝ) ≤ s1 := by rw [hs1]; norm_num; linarith
  have b1h : s1 ≤ 0 := by rw [hs1]; norm_num; linarith
  obtain ⟨l1, u1⟩ := step b1l b1h (by norm_num) le_rfl
  set s2 := t * s1 + (11923683 / 2 ^ 23 : ℝ) with hs2
  have b2l : (-0.039:ℝ) ≤ s2 := by rw [hs2]; norm_num at l1 ⊢; linarith
  have b2h : s2 ≤ 1.4215 := by rw [hs2]; norm_num at u1 ⊢; linarith
  obtain ⟨l2, u2⟩ := step b2l b2h (by norm_num) (by norm_num)
  set s3 := t * s2 + (-4773063 / 2 ^ 24 : ℝ) with hs3
  have b3l : (-0.324:ℝ) ≤ s3 := by rw [hs3]; norm_num at l2 ⊢; linarith
  have b3h : s3 ≤ 1.1371 := by rw [hs3]; norm_num at u2 ⊢; linarith
  obtain ⟨l3, u3⟩ := step b3l b3h (by norm_num) (by norm_num)
  set s4 := t * s3 + (4275331 / 2 ^ 24 : ℝ) with hs4
  have b4l : (-0.07:ℝ) ≤ s4 := by rw [hs4]; norm_num at l3 ⊢; linarith
  have b4h : s4 ≤ 1.392 := by rw [hs4]; norm_num at u3 ⊢; linarith
  obtain ⟨l4, u4⟩ := step b4l b4h (by norm_num) (by norm_num)
  rw [abs_le]; constructor <;> linarith

lemma cK : (0.99:ℝ) ≤ 12102203 / 2 ^ 23 * log 2 ∧ 12102203 / 2 ^ 23 * log 2 ≤ 1 ∧
    1 - 12102203 / 2 ^ 23 * log 2 ≤ 1.4e-8 := by
  have h1 := Real.log_two_gt_d9
  have h2 := Real.log_two_lt_d9
  refine ⟨?_, ?_, ?_⟩ <;> norm_num at h1 h2 ⊢ <;> linarith

lemma dexp {c y : ℝ} (hc1 : c ≤ 1) :
    |exp (-y ^ 2) - exp (-(c * y ^ 2))| ≤ (1 - c) * y ^ 2 * exp (-(c * y ^ 2)) := by
  have hw : 0 ≤ (1 - c) * y ^ 2 := mul_nonneg (by linarith) (sq_nonneg y)
  have e : exp (-y ^ 2) = exp (-(c * y ^ 2)) * exp (-((1 - c) * y ^ 2)) := by
    rw [← exp_add]; ring_nf
  have h1 : 1 - (1 - c) * y ^ 2 ≤ exp (-((1 - c) * y ^ 2)) := by
    have := add_one_le_exp (-((1 - c) * y ^ 2)); linarith
  have h2 : exp (-((1 - c) * y ^ 2)) ≤ 1 := exp_le_one_iff.mpr (by linarith)
  have hp := exp_pos (-(c * y ^ 2))
  have m1 := mul_le_mul_of_nonneg_left h1 hp.le
  have m2 := mul_le_mul_of_nonneg_left h2 hp.le
  rw [e, abs_le]; constructor <;> nlinarith

lemma cube_bound {c y : ℝ} (hy : 0 ≤ y) (hc : 0.99 ≤ c) : y ^ 3 * exp (-(c * y ^ 2)) ≤ 1 := by
  have hw : 0 ≤ c * y ^ 2 := mul_nonneg (by linarith) (sq_nonneg y)
  have hq := quadratic_le_exp_of_nonneg hw
  rw [exp_neg, ← div_eq_mul_inv, div_le_one (exp_pos _)]
  have h1 : y ^ 3 ≤ 1 + 0.99 * y ^ 2 + 0.49 * y ^ 4 := by
    nlinarith [mul_nonneg (sq_nonneg y) (sq_nonneg (0.7 * y - 5 / 7))]
  have h2 : 0.99 * y ^ 2 ≤ c * y ^ 2 := mul_le_mul_of_nonneg_right hc (sq_nonneg y)
  have h3 : 0.49 * y ^ 4 ≤ (c * y ^ 2) ^ 2 / 2 := by
    have : (0.99:ℝ) ^ 2 ≤ c ^ 2 := by nlinarith
    have hy4 : 0 ≤ y ^ 4 := by positivity
    nlinarith
  linarith

lemma sq_bound (y : ℝ) : y ^ 2 * exp (-y ^ 2) ≤ 1 := by
  rw [exp_neg, ← div_eq_mul_inv, div_le_one (exp_pos _)]
  have := add_one_le_exp (y ^ 2); linarith

lemma erf_diff {y z : ℝ} (hy : 0 ≤ y) (hyz : y ≤ z) :
    0 ≤ VoltaChallenge.erf z - VoltaChallenge.erf y ∧
    VoltaChallenge.erf z - VoltaChallenge.erf y ≤ 2 / √π * ((z - y) * exp (-y ^ 2)) := by
  have hint : ∀ a b : ℝ, IntervalIntegrable (fun t : ℝ => exp (-t ^ 2)) MeasureTheory.volume a b :=
    fun a b => (by fun_prop : Continuous fun t : ℝ => exp (-t ^ 2)).intervalIntegrable a b
  have e : VoltaChallenge.erf z - VoltaChallenge.erf y = 2 / √π * ∫ t in y..z, exp (-t ^ 2) := by
    unfold VoltaChallenge.erf
    rw [← mul_sub, intervalIntegral.integral_interval_sub_left (hint 0 z) (hint 0 y)]
  rw [e]
  have h0 : 0 ≤ ∫ t in y..z, exp (-t ^ 2) :=
    intervalIntegral.integral_nonneg hyz (fun t _ => (exp_pos _).le)
  have h1 : ∫ t in y..z, exp (-t ^ 2) ≤ (z - y) * exp (-y ^ 2) := by
    have := intervalIntegral.integral_mono_on hyz (hint y z)
      (intervalIntegrable_const : IntervalIntegrable (fun _ => exp (-y ^ 2)) MeasureTheory.volume y z)
      (fun t ht => exp_le_exp.mpr (by nlinarith [ht.1]))
    simpa using this
  have hk : 0 ≤ 2 / √π := by positivity
  exact ⟨mul_nonneg hk h0, mul_le_mul_of_nonneg_left h1 hk⟩

lemma erfc_bound {z : ℝ} (hz : 0 ≤ z) :
    0 ≤ 1 - VoltaChallenge.erf z ∧ 1 - VoltaChallenge.erf z ≤ 3 * exp (-(8 / 9) * z ^ 2) := by
  have hint : MeasureTheory.Integrable (fun t : ℝ => exp (-t ^ 2)) := by
    have := integrable_exp_neg_mul_sq (b := 1) one_pos
    simpa using this
  have hsplit := intervalIntegral.integral_interval_add_Ioi (a := 0) (b := z)
    hint.integrableOn hint.integrableOn
  have hG : ∫ t in Ioi (0:ℝ), exp (-t ^ 2) = √π / 2 := by
    have := integral_gaussian_Ioi 1
    simpa using this
  have hsp : 0 < √π := Real.sqrt_pos.mpr Real.pi_pos
  set R := ∫ t in Ioi z, exp (-t ^ 2) with hR
  have herf : 1 - VoltaChallenge.erf z = 2 / √π * R := by
    unfold VoltaChallenge.erf
    have : ∫ t in (0:ℝ)..z, exp (-t ^ 2) = √π / 2 - R := by linarith
    rw [this]; field_simp; ring
  have hR0 : 0 ≤ R := MeasureTheory.setIntegral_nonneg measurableSet_Ioi (fun t _ => (exp_pos _).le)
  have hint9 : MeasureTheory.Integrable (fun t : ℝ => exp (-(1 / 9) * t ^ 2)) :=
    integrable_exp_neg_mul_sq (by norm_num)
  have hG9 : ∫ t in Ioi (0:ℝ), exp (-(1 / 9) * t ^ 2) = 3 * √π / 2 := by
    rw [integral_gaussian_Ioi]
    have : π / (1 / 9) = 3 ^ 2 * π := by ring
    rw [this, Real.sqrt_mul (by norm_num), Real.sqrt_sq (by norm_num)]
  have hR1 : R ≤ exp (-(8 / 9) * z ^ 2) * (3 * √π / 2) := by
    calc R ≤ ∫ t in Ioi z, exp (-(8 / 9) * z ^ 2) * exp (-(1 / 9) * t ^ 2) := by
          apply MeasureTheory.setIntegral_mono_on hint.integrableOn
            ((hint9.const_mul _).integrableOn) measurableSet_Ioi
          intro t ht
          rw [← exp_add]; apply exp_le_exp.mpr
          have : z < t := ht
          nlinarith
      _ = exp (-(8 / 9) * z ^ 2) * ∫ t in Ioi z, exp (-(1 / 9) * t ^ 2) :=
          MeasureTheory.integral_const_mul _ _
      _ ≤ exp (-(8 / 9) * z ^ 2) * ∫ t in Ioi 0, exp (-(1 / 9) * t ^ 2) := by
          apply mul_le_mul_of_nonneg_left _ (exp_pos _).le
          apply MeasureTheory.setIntegral_mono_set hint9.integrableOn
          · exact Filter.Eventually.of_forall (fun t => (exp_pos _).le)
          · exact (Ioi_subset_Ioi hz).eventuallyLE
      _ = _ := by rw [hG9]
  constructor
  · rw [herf]; positivity
  · rw [herf]
    calc 2 / √π * R ≤ 2 / √π * (exp (-(8 / 9) * z ^ 2) * (3 * √π / 2)) :=
          mul_le_mul_of_nonneg_left hR1 (by positivity)
      _ = 3 * exp (-(8 / 9) * z ^ 2) := by field_simp

lemma tail1 {z : ℝ} (hz : 5 ≤ z) : z * exp (-(8 / 9) * z ^ 2) ≤ 1.4e-8 := by
  have hz0 : 0 ≤ z := by linarith
  have hw : 0 ≤ (8 / 9) * z ^ 2 := by positivity
  have h := pow_div_factorial_le_exp _ hw 22
  rw [show -(8 / 9) * z ^ 2 = -((8 / 9) * z ^ 2) by ring, exp_neg, ← div_eq_mul_inv,
    div_le_iff₀ (exp_pos _)]
  have h43 : (5:ℝ) ^ 43 ≤ z ^ 43 := pow_le_pow_left₀ (by norm_num) hz 43
  have hf : ((Nat.factorial 22 : ℕ) : ℝ) = 1124000727777607680000 := by norm_num [Nat.factorial]
  rw [hf] at h
  have key : z ≤ 1.4e-8 * (((8 / 9) * z ^ 2) ^ 22 / 1124000727777607680000) := by
    have hm := mul_le_mul_of_nonneg_left h43 hz0
    have e : ((8 / 9) * z ^ 2) ^ 22 = (8 / 9) ^ 22 * (z * z ^ 43) := by ring
    rw [e]
    nlinarith
  nlinarith

lemma tail2 {c y : ℝ} (hy : 5 ≤ y) (hc : 0.99 ≤ c) : y * exp (-(c * y ^ 2)) ≤ 2e-9 := by
  have hy0 : 0 ≤ y := by linarith
  have hc0 : 0 ≤ c := by linarith
  have hw : 0 ≤ c * y ^ 2 := by positivity
  have h := pow_div_factorial_le_exp _ hw 25
  rw [exp_neg, ← div_eq_mul_inv, div_le_iff₀ (exp_pos _)]
  have h49 : (5:ℝ) ^ 49 ≤ y ^ 49 := pow_le_pow_left₀ (by norm_num) hy 49
  have hc25 : (0.99:ℝ) ^ 25 ≤ c ^ 25 := pow_le_pow_left₀ (by norm_num) hc 25
  have hf : ((Nat.factorial 25 : ℕ) : ℝ) = 15511210043330985984000000 := by norm_num [Nat.factorial]
  rw [hf] at h
  have hcy : (0.99:ℝ) ^ 25 * 5 ^ 49 ≤ c ^ 25 * y ^ 49 :=
    mul_le_mul hc25 h49 (by norm_num) (by positivity)
  have hm := mul_le_mul_of_nonneg_left hcy hy0
  have key : y ≤ 2e-9 * ((c * y ^ 2) ^ 25 / 15511210043330985984000000) := by
    have e : (c * y ^ 2) ^ 25 = y * (c ^ 25 * y ^ 49) := by ring
    rw [e]
    nlinarith
  nlinarith

lemma erf_neg (x : ℝ) : VoltaChallenge.erf (-x) = -VoltaChallenge.erf x := by
  unfold VoltaChallenge.erf
  have h : ∫ t in (0:ℝ)..(-x), exp (-t ^ 2) = -∫ t in (0:ℝ)..x, exp (-t ^ 2) := by
    have h1 : ∫ t in (0:ℝ)..(-x), exp (-t ^ 2) = ∫ t in (0:ℝ)..(-x), exp (-(-t) ^ 2) := by
      simp
    rw [h1, intervalIntegral.integral_comp_neg (f := fun t => exp (-t ^ 2))]
    simp only [neg_neg, neg_zero]
    exact intervalIntegral.integral_symm _ _
  rw [h]; ring

noncomputable def X3 (y : ℝ) : ℝ :=
  (-Real.exp (((y * ((0 : ℝ) - y)) * (12102203 / 2 ^ 23 : ℝ)) * Real.log (2 : ℝ))) *
    Pr ((1 : ℝ) / ((y * (10992133 / 2 ^ 25 : ℝ)) + (1 : ℝ))) + (1 : ℝ)

lemma core (u : ℝ) (hu : 0 ≤ u) :
    |0.5 * u * (X3 (u * (11863283 / 2 ^ 24 : ℝ)) -
      VoltaChallenge.erf (u * (6369051672525773 / 2 ^ 53 : ℝ)))| ≤ 0.0000003 := by
  obtain ⟨hc1, hc2, hc3⟩ := cK
  have hk2 := kap.2
  set c : ℝ := 12102203 / 2 ^ 23 * log 2 with hcdef
  set β : ℝ := 11863283 / 2 ^ 24 with hβdef
  set γ : ℝ := 6369051672525773 / 2 ^ 53 with hγdef
  have hβ : 0 < β := by rw [hβdef]; norm_num
  have hβγ : β ≤ γ := by rw [hβdef, hγdef]; norm_num
  set y := u * β with hy
  set z := u * γ with hz
  have hy0 : 0 ≤ y := mul_nonneg hu hβ.le
  have hyz : y ≤ z := mul_le_mul_of_nonneg_left hβγ hu
  have hz0 : 0 ≤ z := hy0.trans hyz
  have hX : X3 y = 1 - exp (-(c * y ^ 2)) * Pr (tR y) := by
    unfold X3 tR
    rw [show y * (0 - y) * (12102203 / 2 ^ 23 : ℝ) * log 2 = -(c * y ^ 2) by rw [hcdef]; ring]
    ring
  have hPt : |Pr (tR y)| ≤ 1.4 := Pr_abs (tR_mem hy0).1 (tR_mem hy0).2
  have hu' : 0.5 * u = (0.5 / β) * y := by rw [hy]; field_simp
  have hu'' : 0.5 * u = (0.5 / γ) * z := by
    have : 0 < γ := lt_of_lt_of_le hβ hβγ
    rw [hz]; field_simp
  have hpos : 0 ≤ 0.5 * u := by linarith
  have hkH : (0:ℝ) ≤ ((kHi:ℚ):ℝ) := le_trans (by positivity) hk2
  rcases le_or_gt y 5 with h5 | h5
  · have hE := main_bound y hy0 h5
    have hd := dexp (y := y) hc2
    have hy3 := cube_bound hy0 hc1
    have hy2 := sq_bound y
    obtain ⟨hd0, hd1⟩ := erf_diff hy0 hyz
    have hzy : z - y = y * (γ / β - 1) := by rw [hy, hz]; field_simp
    have e : X3 y - VoltaChallenge.erf z = Ef y + Pr (tR y) * (exp (-y ^ 2) - exp (-(c * y ^ 2))) +
        (VoltaChallenge.erf y - VoltaChallenge.erf z) := by
      rw [hX]; unfold Ef; ring
    rw [e, abs_mul, abs_of_nonneg hpos]
    have t1 : |Ef y + Pr (tR y) * (exp (-y ^ 2) - exp (-(c * y ^ 2))) +
        (VoltaChallenge.erf y - VoltaChallenge.erf z)| ≤
        |Ef y| + 1.4 * ((1 - c) * y ^ 2 * exp (-(c * y ^ 2))) +
          (VoltaChallenge.erf z - VoltaChallenge.erf y) := by
      have a1 := abs_add_le (Ef y + Pr (tR y) * (exp (-y ^ 2) - exp (-(c * y ^ 2))))
        (VoltaChallenge.erf y - VoltaChallenge.erf z)
      have a2 := abs_add_le (Ef y) (Pr (tR y) * (exp (-y ^ 2) - exp (-(c * y ^ 2))))
      have a3 : |Pr (tR y) * (exp (-y ^ 2) - exp (-(c * y ^ 2)))| ≤
          1.4 * ((1 - c) * y ^ 2 * exp (-(c * y ^ 2))) := by
        rw [abs_mul]; exact mul_le_mul hPt hd (abs_nonneg _) (by norm_num)
      have a4 : |VoltaChallenge.erf y - VoltaChallenge.erf z| =
          VoltaChallenge.erf z - VoltaChallenge.erf y := by
        rw [abs_sub_comm]; exact abs_of_nonneg hd0
      linarith
    have m := mul_le_mul_of_nonneg_left t1 hpos
    have hb0 : (0:ℝ) ≤ 0.5 / β := by positivity
    have A1 : 0.5 * u * |Ef y| ≤ (0.5 / β) * (37 / 10 ^ 8) := by
      rw [hu', mul_assoc]; exact mul_le_mul_of_nonneg_left hE hb0
    have A2 : 0.5 * u * (1.4 * ((1 - c) * y ^ 2 * exp (-(c * y ^ 2)))) ≤
        (0.5 / β) * 1.4 * 1.4e-8 := by
      rw [hu']
      have h1 : (1 - c) * (y ^ 3 * exp (-(c * y ^ 2))) ≤ 1.4e-8 * 1 :=
        mul_le_mul hc3 hy3 (mul_nonneg (pow_nonneg hy0 3) (exp_pos _).le) (by norm_num)
      have e2 : 0.5 / β * y * (1.4 * ((1 - c) * y ^ 2 * exp (-(c * y ^ 2)))) =
          (0.5 / β * 1.4) * ((1 - c) * (y ^ 3 * exp (-(c * y ^ 2)))) := by ring
      rw [e2]
      have := mul_le_mul_of_nonneg_left h1 (by positivity : (0:ℝ) ≤ 0.5 / β * 1.4)
      linarith
    have A3 : 0.5 * u * (VoltaChallenge.erf z - VoltaChallenge.erf y) ≤
        (0.5 / β) * (((kHi:ℚ):ℝ) * ((γ / β - 1) * 1)) := by
      rw [hu']
      have hd1' : VoltaChallenge.erf z - VoltaChallenge.erf y ≤
          2 / √π * (y * (γ / β - 1) * exp (-y ^ 2)) := by rw [← hzy]; exact hd1
      have hg : 0 ≤ γ / β - 1 := by rw [hβdef, hγdef]; norm_num
      have s2 : 2 / √π * ((γ / β - 1) * (y ^ 2 * exp (-y ^ 2))) ≤ ((kHi:ℚ):ℝ) * ((γ / β - 1) * 1) :=
        mul_le_mul hk2 (mul_le_mul_of_nonneg_left hy2 hg)
          (mul_nonneg hg (mul_nonneg (sq_nonneg y) (exp_pos _).le)) hkH
      calc 0.5 / β * y * (VoltaChallenge.erf z - VoltaChallenge.erf y)
          ≤ 0.5 / β * y * (2 / √π * (y * (γ / β - 1) * exp (-y ^ 2))) :=
            mul_le_mul_of_nonneg_left hd1' (mul_nonneg hb0 hy0)
        _ = 0.5 / β * (2 / √π * ((γ / β - 1) * (y ^ 2 * exp (-y ^ 2)))) := by ring
        _ ≤ 0.5 / β * (((kHi:ℚ):ℝ) * ((γ / β - 1) * 1)) := mul_le_mul_of_nonneg_left s2 hb0
    have fin : (0.5 / β) * (37 / 10 ^ 8) + (0.5 / β) * 1.4 * 1.4e-8 +
        (0.5 / β) * (((kHi:ℚ):ℝ) * ((γ / β - 1) * 1)) ≤ 0.0000003 := by
      rw [hβdef, hγdef]; simp only [kHi, sLo]; push_cast; norm_num
    linarith
  · have hz5 : 5 ≤ z := by linarith
    obtain ⟨hf0, hf1⟩ := erfc_bound hz0
    have t1 := tail1 hz5
    have t2 := tail2 h5.le hc1
    have e : X3 y - VoltaChallenge.erf z =
        (1 - VoltaChallenge.erf z) - Pr (tR y) * exp (-(c * y ^ 2)) := by rw [hX]; ring
    rw [e, abs_mul, abs_of_nonneg hpos]
    have tt : |(1 - VoltaChallenge.erf z) - Pr (tR y) * exp (-(c * y ^ 2))| ≤
        (1 - VoltaChallenge.erf z) + 1.4 * exp (-(c * y ^ 2)) := by
      have a1 : |(1 - VoltaChallenge.erf z) - Pr (tR y) * exp (-(c * y ^ 2))| ≤
          |1 - VoltaChallenge.erf z| + |Pr (tR y) * exp (-(c * y ^ 2))| := by
        rw [sub_eq_add_neg]
        exact (abs_add_le _ _).trans (le_of_eq (by rw [abs_neg]))
      have a2 : |Pr (tR y) * exp (-(c * y ^ 2))| ≤ 1.4 * exp (-(c * y ^ 2)) := by
        rw [abs_mul, abs_of_pos (exp_pos _)]
        exact mul_le_mul_of_nonneg_right hPt (exp_pos _).le
      rw [abs_of_nonneg hf0] at a1
      linarith
    have m := mul_le_mul_of_nonneg_left tt hpos
    have hg0 : (0:ℝ) ≤ 0.5 / γ := by rw [hγdef]; norm_num
    have hb0 : (0:ℝ) ≤ 0.5 / β := by positivity
    have B1 : 0.5 * u * (1 - VoltaChallenge.erf z) ≤ (0.5 / γ) * (3 * 1.4e-8) := by
      rw [hu'']
      calc 0.5 / γ * z * (1 - VoltaChallenge.erf z)
          ≤ 0.5 / γ * z * (3 * exp (-(8 / 9) * z ^ 2)) :=
            mul_le_mul_of_nonneg_left hf1 (mul_nonneg hg0 hz0)
        _ = 0.5 / γ * (3 * (z * exp (-(8 / 9) * z ^ 2))) := by ring
        _ ≤ 0.5 / γ * (3 * 1.4e-8) :=
            mul_le_mul_of_nonneg_left (mul_le_mul_of_nonneg_left t1 (by norm_num)) hg0
    have B2 : 0.5 * u * (1.4 * exp (-(c * y ^ 2))) ≤ (0.5 / β) * (1.4 * 2e-9) := by
      rw [hu']
      calc 0.5 / β * y * (1.4 * exp (-(c * y ^ 2))) = 0.5 / β * (1.4 * (y * exp (-(c * y ^ 2)))) := by
            ring
        _ ≤ 0.5 / β * (1.4 * 2e-9) :=
            mul_le_mul_of_nonneg_left (mul_le_mul_of_nonneg_left t2 (by norm_num)) hb0
    have fin : (0.5 / γ) * (3 * 1.4e-8) + (0.5 / β) * (1.4 * 2e-9) ≤ 0.0000003 := by
      rw [hβdef, hγdef]; norm_num
    linarith

theorem y_0 : VoltaChallenge.y_0 := by
  intro v0 x0 x1 x2 x3
  have hx3 : x3 = X3 x1 := rfl
  rw [hx3]
  rcases le_or_gt 0 v0 with hv | hv
  · have hx0 : x0 ≥ 0 := mul_nonneg hv (by norm_num)
    have hx1 : x1 = v0 * (11863283 / 2 ^ 24 : ℝ) := abs_of_nonneg hx0
    rw [if_pos hx0, hx1]
    have := core v0 hv
    convert this using 2
    ring
  · have hneg : v0 * (11863283 / 2 ^ 24 : ℝ) < 0 := mul_neg_of_neg_of_pos hv (by norm_num)
    have hx0 : ¬ (x0 ≥ 0) := not_le.mpr hneg
    have hx1 : x1 = (-v0) * (11863283 / 2 ^ 24 : ℝ) := by
      show |v0 * (11863283 / 2 ^ 24 : ℝ)| = _
      rw [abs_of_neg hneg]; ring
    rw [if_neg hx0, hx1]
    have := core (-v0) (by linarith)
    have he : VoltaChallenge.erf (v0 * (6369051672525773 / 2 ^ 53 : ℝ)) =
        -VoltaChallenge.erf ((-v0) * (6369051672525773 / 2 ^ 53 : ℝ)) := by
      rw [← erf_neg]; congr 1; ring
    rw [he]
    convert this using 2
    ring

end VoltaProofs
