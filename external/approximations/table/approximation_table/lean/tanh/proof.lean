import challenge

namespace VoltaProofs

open Real

def evR : List ℚ → ℝ → ℝ
  | [], _ => 0
  | c :: cs, x => (c : ℝ) + x * evR cs x

@[simp] lemma evR_nil (x : ℝ) : evR [] x = 0 := rfl
@[simp] lemma evR_cons (c : ℚ) (cs : List ℚ) (x : ℝ) :
    evR (c :: cs) x = (c : ℝ) + x * evR cs x := rfl

def addL : List ℚ → List ℚ → List ℚ
  | [], q => q
  | a :: p, [] => a :: p
  | a :: p, b :: q => (a + b) :: addL p q

lemma evR_addL : ∀ (p q : List ℚ) (x : ℝ), evR (addL p q) x = evR p x + evR q x
  | [], q, x => by simp [addL]
  | a :: p, [], x => by simp [addL]
  | a :: p, b :: q, x => by
      simp only [addL, evR_cons, evR_addL p q x]; push_cast; ring

def smulL (a : ℚ) : List ℚ → List ℚ
  | [] => []
  | c :: cs => (a * c) :: smulL a cs

lemma evR_smulL (a : ℚ) : ∀ (p : List ℚ) (x : ℝ), evR (smulL a p) x = a * evR p x
  | [], x => by simp [smulL]
  | c :: cs, x => by simp only [smulL, evR_cons, evR_smulL a cs x]; push_cast; ring

def mulL : List ℚ → List ℚ → List ℚ
  | [], _ => []
  | c :: cs, q => addL (smulL c q) (0 :: mulL cs q)

lemma evR_mulL : ∀ (p q : List ℚ) (x : ℝ), evR (mulL p q) x = evR p x * evR q x
  | [], q, x => by simp [mulL]
  | c :: cs, q, x => by
      simp only [mulL, evR_addL, evR_smulL, evR_cons, evR_mulL cs q x]; push_cast; ring

def subL (p q : List ℚ) : List ℚ := addL p (smulL (-1) q)

lemma evR_subL (p q : List ℚ) (x : ℝ) : evR (subL p q) x = evR p x - evR q x := by
  simp only [subL, evR_addL, evR_smulL]; push_cast; ring

def mlin (a : ℚ) : ℚ → List ℚ → List ℚ
  | prev, [] => [prev]
  | prev, x :: xs => (a * x + prev) :: mlin a x xs

lemma evR_mlin (a : ℚ) : ∀ (prev : ℚ) (s : List ℚ) (h : ℝ),
    evR (mlin a prev s) h = prev + ((a : ℝ) + h) * evR s h
  | prev, [], h => by simp [mlin]
  | prev, x :: xs, h => by
      simp only [mlin, evR_cons, evR_mlin a x xs h]; push_cast; ring

def shift (a : ℚ) : List ℚ → List ℚ
  | [] => []
  | c :: cs => addL [c] (mlin a 0 (shift a cs))

lemma evR_shift (a : ℚ) : ∀ (p : List ℚ) (h : ℝ), evR (shift a p) h = evR p ((a : ℝ) + h)
  | [], h => by simp [shift]
  | c :: cs, h => by
      simp only [shift, evR_addL, evR_mlin, evR_shift a cs h, evR_cons, evR_nil]; push_cast; ring

def qabs (c : ℚ) : ℚ := if c < 0 then -c else c

lemma qabs_cast (c : ℚ) : ((qabs c : ℚ) : ℝ) = |(c : ℝ)| := by
  unfold qabs
  split_ifs with h
  · have : (c : ℝ) < 0 := by exact_mod_cast h
    rw [abs_of_neg this]; push_cast; ring
  · have : (0 : ℝ) ≤ c := by exact_mod_cast (not_lt.mp h)
    rw [abs_of_nonneg this]

def ab (w : ℚ) : List ℚ → ℚ
  | [] => 0
  | c :: cs => qabs c + w * ab w cs

lemma ab_bound (w : ℚ) : ∀ (p : List ℚ) (h : ℝ), |h| ≤ w → |evR p h| ≤ (ab w p : ℝ)
  | [], h, _ => by simp [ab]
  | c :: cs, h, hh => by
      have ih := ab_bound w cs h hh
      have hw : (0:ℝ) ≤ w := le_trans (abs_nonneg h) hh
      simp only [ab, evR_cons]
      push_cast
      rw [qabs_cast]
      have h1 : |h * evR cs h| ≤ (w:ℝ) * (ab w cs : ℝ) := by
        rw [abs_mul]; exact mul_le_mul hh ih (abs_nonneg _) hw
      have h2 := abs_add_le (c:ℝ) (h * evR cs h)
      linarith

def lowB (w : ℚ) : List ℚ → ℚ
  | [] => 0
  | c :: cs => c - w * ab w cs

lemma lowB_le (w : ℚ) (p : List ℚ) (h : ℝ) (hh : |h| ≤ w) : (lowB w p : ℝ) ≤ evR p h := by
  cases p with
  | nil => simp [lowB]
  | cons c cs =>
    have hb := ab_bound w cs h hh
    have hw : (0:ℝ) ≤ w := le_trans (abs_nonneg h) hh
    simp only [lowB, evR_cons]
    push_cast
    have h1 : |h * evR cs h| ≤ (w:ℝ) * (ab w cs : ℝ) := by
      rw [abs_mul]; exact mul_le_mul hh hb (abs_nonneg _) hw
    have h2 := neg_abs_le (h * evR cs h)
    linarith

def nodeOK (p : List ℚ) (lo hi : ℚ) : Bool :=
  decide (0 < lowB ((hi - lo) / 2) (shift ((lo + hi) / 2) p))

def check (p : List ℚ) : ℕ → ℚ → ℚ → Bool
  | 0, lo, hi => nodeOK p lo hi
  | n + 1, lo, hi => nodeOK p lo hi ||
      (check p n lo ((lo + hi) / 2) && check p n ((lo + hi) / 2) hi)

lemma nodeOK_sound (p : List ℚ) (lo hi : ℚ) (H : nodeOK p lo hi = true) (x : ℝ)
    (h1 : (lo : ℝ) ≤ x) (h2 : x ≤ hi) : 0 < evR p x := by
  unfold nodeOK at H
  have H' : (0 : ℚ) < lowB ((hi - lo) / 2) (shift ((lo + hi) / 2) p) := of_decide_eq_true H
  have e := evR_shift ((lo + hi) / 2) p (x - (((lo + hi) / 2 : ℚ) : ℝ))
  rw [show (((lo + hi) / 2 : ℚ) : ℝ) + (x - (((lo + hi) / 2 : ℚ) : ℝ)) = x by ring] at e
  have hh : |x - (((lo + hi) / 2 : ℚ) : ℝ)| ≤ (((hi - lo) / 2 : ℚ) : ℝ) := by
    push_cast
    rw [abs_le]; constructor <;> linarith
  have := lowB_le ((hi - lo) / 2) (shift ((lo + hi) / 2) p) _ hh
  have H'' : (0:ℝ) < (lowB ((hi - lo) / 2) (shift ((lo + hi) / 2) p) : ℝ) := by exact_mod_cast H'
  linarith

lemma check_sound (p : List ℚ) : ∀ (n : ℕ) (lo hi : ℚ), check p n lo hi = true →
    ∀ x : ℝ, (lo : ℝ) ≤ x → x ≤ hi → 0 < evR p x
  | 0, lo, hi, H, x, h1, h2 => nodeOK_sound p lo hi H x h1 h2
  | n + 1, lo, hi, H, x, h1, h2 => by
    simp only [check, Bool.or_eq_true, Bool.and_eq_true] at H
    rcases H with H | ⟨Ha, Hb⟩
    · exact nodeOK_sound p lo hi H x h1 h2
    · rcases le_total x (((lo + hi) / 2 : ℚ) : ℝ) with hx | hx
      · exact check_sound p n lo _ Ha x h1 hx
      · exact check_sound p n _ hi Hb x hx h2

def pL : List ℚ := [0, 1, 0, -11184621 / 2 ^ 25, 0, 8935745 / 2 ^ 26, 0, -7020119 / 2 ^ 27, 0,
  4225089 / 2 ^ 28]
def SL : List ℚ := [1, 1, 1/2, 1/6, 1/24, 1/120, 1/720, 1/5040, 1/40320, 1/362880, 1/3628800]
def RL : List ℚ := [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 12 / (39916800 * 11)]
def SmR : List ℚ := subL SL RL
def SpR : List ℚ := addL SL RL
def GLq : List ℚ := addL [1 - 9 / 10 ^ 8] (smulL (-1) pL)
def HLq : List ℚ := addL [1 + 9 / 10 ^ 8] (smulL (-1) pL)
def FA : List ℚ := subL (mulL (mulL SmR SmR) HLq) (addL [1 - 9 / 10 ^ 8] pL)
def FB : List ℚ := subL (addL [1 + 9 / 10 ^ 8] pL) (mulL (mulL SpR SpR) GLq)
def hiQ : ℚ := 6000001 / 10000000

theorem chkFA : check FA 16 0 hiQ = true := by decide +kernel
theorem chkFB : check FB 16 0 hiQ = true := by decide +kernel
theorem chkGL : check GLq 16 0 hiQ = true := by decide +kernel
theorem chkSm : check SmR 16 0 hiQ = true := by decide +kernel

noncomputable def tE (v : ℝ) : ℝ := (Real.exp (2 * v) - 1) / (Real.exp (2 * v) + 1)

lemma tE_neg (y : ℝ) : tE (-y) = - tE y := by
  apply eq_neg_of_add_eq_zero_left
  unfold tE
  have hE : 0 < Real.exp (2 * y) := Real.exp_pos _
  have hE' : 0 < Real.exp (2 * -y) := Real.exp_pos _
  have hm : Real.exp (2 * -y) * Real.exp (2 * y) = 1 := by
    rw [← Real.exp_add]; simp
  rw [div_add_div _ _ (by positivity) (by positivity), div_eq_zero_iff]
  left
  linear_combination 2 * hm

noncomputable def Pr (y : ℝ) : ℝ :=
  (((((((((4225089 / 2 ^ 28 : ℝ) * (y * y)) + (-7020119 / 2 ^ 27 : ℝ)) * (y * y)) +
    (8935745 / 2 ^ 26 : ℝ)) * (y * y)) + (-11184621 / 2 ^ 25 : ℝ)) * (y * y)) * y) + y

lemma evR_pL (y : ℝ) : evR pL y = Pr y := by
  simp only [pL, Pr, evR_cons, evR_nil]; push_cast; ring

lemma evR_SL (y : ℝ) : evR SL y = ∑ m ∈ Finset.range 11, y ^ m / (m.factorial : ℝ) := by
  simp only [SL, evR_cons, evR_nil, Finset.sum_range_succ, Finset.sum_range_zero]
  norm_num [Nat.factorial]
  ring

lemma L1 (y : ℝ) (h0 : 0 ≤ y) (h1 : y ≤ 6000001 / 10000000) :
    |Pr y - tE y| ≤ (9 / 10 ^ 8 : ℝ) := by
  have hy : y ≤ (hiQ : ℝ) := by
    have : (hiQ : ℝ) = 6000001 / 10000000 := by unfold hiQ; push_cast; ring
    rw [this]; exact h1
  have h0' : ((0:ℚ):ℝ) ≤ y := by simpa using h0
  have hA := check_sound FA 16 0 hiQ chkFA y h0' hy
  have hB := check_sound FB 16 0 hiQ chkFB y h0' hy
  have hG := check_sound GLq 16 0 hiQ chkGL y h0' hy
  have hSm := check_sound SmR 16 0 hiQ chkSm y h0' hy
  simp only [FA, FB, GLq, HLq, SmR, SpR, evR_subL, evR_mulL, evR_addL, evR_smulL, evR_cons,
    evR_nil, mul_zero, add_zero] at hA hB hG hSm
  push_cast at hA hB hG hSm
  have hy1 : |y| ≤ 1 := by rw [abs_of_nonneg h0]; linarith
  have hb : |Real.exp y - ∑ m ∈ Finset.range 11, y ^ m / (m.factorial : ℝ)| ≤
      |y| ^ 11 * ((Nat.succ 11 : ℕ) / ((Nat.factorial 11 : ℕ) * (11 : ℕ)) : ℝ) :=
    Real.exp_bound hy1 (by norm_num)
  have e1 : ((Nat.succ 11 : ℕ) / ((Nat.factorial 11 : ℕ) * (11 : ℕ)) : ℝ) =
      12 / (39916800 * 11) := by
    norm_num [Nat.factorial]
  have hR : evR RL y = y ^ 11 * (12 / (39916800 * 11)) := by
    simp only [RL, evR_cons, evR_nil]; push_cast; ring
  rw [e1, abs_of_nonneg h0, ← evR_SL, ← hR] at hb
  obtain ⟨hlo, hhi⟩ := abs_le.mp hb
  have hE : Real.exp (2 * y) = Real.exp y * Real.exp y := by rw [two_mul, Real.exp_add]
  have hX := Real.exp_pos y
  have hE1 : (evR SL y - evR RL y) * (evR SL y - evR RL y) ≤ Real.exp y * Real.exp y :=
    mul_le_mul (by linarith) (by linarith) (by linarith) hX.le
  have hE2 : Real.exp y * Real.exp y ≤ (evR SL y + evR RL y) * (evR SL y + evR RL y) :=
    mul_le_mul (by linarith) (by linarith) hX.le (by linarith)
  rw [← evR_pL]
  unfold tE
  rw [hE]
  have hpos : 0 < Real.exp y * Real.exp y + 1 := by positivity
  rw [abs_sub_le_iff]
  constructor
  · have : evR pL y - 9 / 10 ^ 8 ≤
        (Real.exp y * Real.exp y - 1) / (Real.exp y * Real.exp y + 1) := by
      rw [le_div_iff₀ hpos]
      nlinarith [mul_le_mul_of_nonneg_right hE1
        (show (0:ℝ) ≤ 1 + 9 / 10 ^ 8 - evR pL y by linarith)]
    linarith
  · have : (Real.exp y * Real.exp y - 1) / (Real.exp y * Real.exp y + 1) ≤
        evR pL y + 9 / 10 ^ 8 := by
      rw [div_le_iff₀ hpos]
      nlinarith [mul_le_mul_of_nonneg_right hE2
        (show (0:ℝ) ≤ 1 - 9 / 10 ^ 8 - evR pL y by linarith)]
    linarith

lemma L2 (y : ℝ) (h0 : 0 ≤ y) :
    |(((1 : ℝ) / (Real.exp ((y * (2.8853900432586669921875 : ℝ)) * Real.log (2 : ℝ)) + (1 : ℝ)))
      * (-2 : ℝ)) + (1 : ℝ) - tE y| ≤ (9 / 10 ^ 8 : ℝ) := by
  have l1 := Real.log_two_gt_d9
  have l2 := Real.log_two_lt_d9
  have hK1 : (2.8853900432586669921875 : ℝ) * Real.log 2 ≤ 2 := by linarith
  have hK2 : 2 - 3 / 10 ^ 8 ≤ (2.8853900432586669921875 : ℝ) * Real.log 2 := by linarith
  unfold tE
  rw [show (y * (2.8853900432586669921875 : ℝ)) * Real.log 2 =
    y * ((2.8853900432586669921875 : ℝ) * Real.log 2) by ring]
  set K := (2.8853900432586669921875 : ℝ) * Real.log 2 with hK
  have hA1 : 1 + y * K ≤ Real.exp (y * K) := by linarith [Real.add_one_le_exp (y * K)]
  have hA0 : 0 < Real.exp (y * K) := Real.exp_pos _
  have hBA : Real.exp (2 * y) = Real.exp (y * K) * Real.exp (2 * y - y * K) := by
    rw [← Real.exp_add]; congr 1; ring
  set t := 2 * y - y * K with ht
  have ht0 : 0 ≤ t := by rw [ht]; nlinarith
  have ht1 : t ≤ 3 / 10 ^ 8 * y := by rw [ht]; nlinarith
  have het : Real.exp t - 1 ≤ t * Real.exp t := by
    have h := Real.add_one_le_exp (-t)
    have h2 : Real.exp (-t) * Real.exp t = 1 := by rw [← Real.exp_add]; simp
    have h3 := mul_le_mul_of_nonneg_right h (Real.exp_pos t).le
    nlinarith
  have het1 : 1 ≤ Real.exp t := Real.one_le_exp ht0
  set A := Real.exp (y * K) with hA
  set T := Real.exp t with hT
  rw [hBA]
  have hAT : 0 ≤ A * T := by positivity
  have hyAT : 0 ≤ y * (A * T) := mul_nonneg h0 hAT
  have hd1 : 0 < A + 1 := by linarith
  have hd2 : 0 < A * T + 1 := by linarith
  have key : (1 / (A + 1)) * (-2) + 1 - (A * T - 1) / (A * T + 1) =
      -(2 * (A * T - A) / ((A + 1) * (A * T + 1))) := by
    field_simp
    ring
  have hnum : 0 ≤ 2 * (A * T - A) := by nlinarith
  rw [key, abs_neg, abs_of_nonneg (div_nonneg hnum (by positivity)), div_le_iff₀ (by positivity)]
  have p1 : A * (T - 1) ≤ A * (t * T) := mul_le_mul_of_nonneg_left het hA0.le
  have p2 : (A * T) * t ≤ (A * T) * (3 / 10 ^ 8 * y) := mul_le_mul_of_nonneg_left ht1 hAT
  have p3 : (2 + y * K) * (A * T) ≤ (A + 1) * (A * T + 1) :=
    mul_le_mul (by linarith) (by linarith) hAT hd1.le
  have p4 : (2 - 3 / 10 ^ 8) * (y * (A * T)) ≤ K * (y * (A * T)) :=
    mul_le_mul_of_nonneg_right hK2 hyAT
  nlinarith

lemma L3 (y : ℝ) (h : (9.010913848876953125 : ℝ) ≤ y) : |1 - tE y| ≤ (9 / 10 ^ 8 : ℝ) := by
  unfold tE
  have hB : (23000000 : ℝ) ≤ Real.exp (2 * y) := by
    have h1 : Real.exp 18 ≤ Real.exp (2 * y) := Real.exp_le_exp.mpr (by linarith)
    have h2 : Real.exp 18 = Real.exp 1 ^ 18 := by rw [← Real.exp_nat_mul]; norm_num
    have h3 : (2.7 : ℝ) ^ 18 ≤ Real.exp 1 ^ 18 := by
      gcongr
      linarith [Real.exp_one_gt_d9]
    have h4 : (23000000 : ℝ) ≤ 2.7 ^ 18 := by norm_num
    linarith
  have hpos : 0 < Real.exp (2 * y) + 1 := by positivity
  have key : 1 - (Real.exp (2 * y) - 1) / (Real.exp (2 * y) + 1) =
      2 / (Real.exp (2 * y) + 1) := by
    rw [eq_div_iff hpos.ne', sub_mul, div_mul_cancel₀ _ hpos.ne']; ring
  rw [key, abs_of_pos (by positivity), div_le_iff₀ hpos]
  linarith

noncomputable def fB (x0 : ℝ) : ℝ :=
  if x0 ≥ (9.010913848876953125 : ℝ) then (1 : ℝ) else
    (((1 : ℝ) / (Real.exp ((x0 * (2.8853900432586669921875 : ℝ)) * Real.log (2 : ℝ)) + (1 : ℝ)))
      * (-2 : ℝ)) + (1 : ℝ)

lemma fB_nonneg (y : ℝ) (h0 : 0 ≤ y) : 0 ≤ fB y := by
  unfold fB
  split_ifs with h
  · norm_num
  · have hA : 1 ≤ Real.exp ((y * (2.8853900432586669921875 : ℝ)) * Real.log (2 : ℝ)) :=
      Real.one_le_exp (mul_nonneg (mul_nonneg h0 (by norm_num)) (Real.log_nonneg (by norm_num)))
    have h2 : 1 / (Real.exp ((y * (2.8853900432586669921875 : ℝ)) * Real.log (2 : ℝ)) + 1)
        ≤ 1 / 2 := one_div_le_one_div_of_le (by norm_num) (by linarith)
    linarith

lemma fB_bound (y : ℝ) (h0 : 0 ≤ y) : |fB y - tE y| ≤ (9 / 10 ^ 8 : ℝ) := by
  unfold fB
  split_ifs with h
  · exact L3 y h
  · exact L2 y h0

theorem y_0 : VoltaChallenge.y_0 := by
  intro v0
  show abs ((if abs v0 < (5033165 / 2 ^ 23 : ℝ) then Pr v0 else
      if v0 < 0 then -(abs (fB (abs v0))) else fB (abs v0)) - tE v0) ≤ (0.00000009 : ℝ)
  have hε : (0.00000009 : ℝ) = 9 / 10 ^ 8 := by norm_num
  rw [hε]
  have hX : (5033165 / 2 ^ 23 : ℝ) ≤ 6000001 / 10000000 := by norm_num
  split_ifs with h1 h2
  · rcases le_or_gt 0 v0 with hv | hv
    · rw [abs_of_nonneg hv] at h1
      exact L1 v0 hv (by linarith)
    · rw [abs_of_neg hv] at h1
      have := L1 (-v0) (by linarith) (by linarith)
      rw [show Pr v0 = - Pr (-v0) by unfold Pr; ring, show tE v0 = - tE (-v0) by
        rw [tE_neg, neg_neg]]
      rw [show -Pr (-v0) - -tE (-v0) = -(Pr (-v0) - tE (-v0)) by ring, abs_neg]
      exact this
  · have hv : |v0| = -v0 := abs_of_neg h2
    rw [abs_of_nonneg (fB_nonneg _ (abs_nonneg _)), hv]
    have := fB_bound (-v0) (by linarith)
    rw [show tE v0 = - tE (-v0) by rw [tE_neg, neg_neg]]
    rw [show -fB (-v0) - -tE (-v0) = -(fB (-v0) - tE (-v0)) by ring, abs_neg]
    exact this
  · have hv : 0 ≤ v0 := not_lt.mp h2
    rw [abs_of_nonneg hv]
    exact fB_bound v0 hv

end VoltaProofs
