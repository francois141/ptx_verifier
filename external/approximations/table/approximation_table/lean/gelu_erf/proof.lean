import challenge

namespace VoltaProofs

open MeasureTheory Set

/-! ## Rational polynomial arithmetic (computable) and its real semantics -/

def qabs (q : ℚ) : ℚ := if q < 0 then -q else q

theorem qabs_cast (q : ℚ) : ((qabs q : ℚ) : ℝ) = |(q : ℝ)| := by
  unfold qabs
  split_ifs with h
  · have h' : (q : ℝ) < 0 := by exact_mod_cast h
    rw [abs_of_neg h', Rat.cast_neg]
  · have h' : (0 : ℝ) ≤ q := by exact_mod_cast not_lt.mp h
    rw [abs_of_nonneg h']

noncomputable def ev : List ℚ → ℝ → ℝ
  | [], _ => 0
  | a :: p, x => (a : ℝ) + x * ev p x

def evq : List ℚ → ℚ → ℚ
  | [], _ => 0
  | a :: p, x => a + x * evq p x

theorem evq_cast (p : List ℚ) (x : ℚ) : ((evq p x : ℚ) : ℝ) = ev p (x : ℝ) := by
  induction p with
  | nil => simp [evq, ev]
  | cons a p ih => simp [evq, ev, ih]

def padd : List ℚ → List ℚ → List ℚ
  | [], q => q
  | a :: p, [] => a :: p
  | a :: p, b :: q => (a + b) :: padd p q

theorem ev_padd (p q : List ℚ) (x : ℝ) : ev (padd p q) x = ev p x + ev q x := by
  induction p generalizing q with
  | nil => simp [padd, ev]
  | cons a p ih =>
    cases q with
    | nil => simp [padd, ev]
    | cons b q => simp only [padd, ev, ih]; push_cast; ring

def psmul (c : ℚ) : List ℚ → List ℚ
  | [] => []
  | a :: p => (c * a) :: psmul c p

theorem ev_psmul (c : ℚ) (p : List ℚ) (x : ℝ) : ev (psmul c p) x = c * ev p x := by
  induction p with
  | nil => simp [psmul, ev]
  | cons a p ih => simp only [psmul, ev, ih]; push_cast; ring

def pmul : List ℚ → List ℚ → List ℚ
  | [], _ => []
  | a :: p, q => padd (psmul a q) (0 :: pmul p q)

theorem ev_pmul (p q : List ℚ) (x : ℝ) : ev (pmul p q) x = ev p x * ev q x := by
  induction p with
  | nil => simp [pmul, ev]
  | cons a p ih => simp only [pmul, ev, ev_padd, ev_psmul, ih]; push_cast; ring

def pcomp : List ℚ → List ℚ → List ℚ
  | [], _ => []
  | a :: p, q => padd [a] (pmul q (pcomp p q))

theorem ev_pcomp (p q : List ℚ) (x : ℝ) : ev (pcomp p q) x = ev p (ev q x) := by
  induction p with
  | nil => simp [pcomp, ev]
  | cons a p ih => simp only [pcomp, ev, ev_padd, ev_pmul, ih]; push_cast; ring

def pshift (p : List ℚ) (m : ℚ) : List ℚ := pcomp p [m, 1]

theorem ev_pshift (p : List ℚ) (m : ℚ) (t : ℝ) : ev (pshift p m) t = ev p ((m : ℝ) + t) := by
  simp [pshift, ev_pcomp, ev]

def pder : List ℚ → List ℚ
  | [] => []
  | _ :: p => padd p (0 :: pder p)

theorem hasDerivAt_ev (p : List ℚ) (x : ℝ) : HasDerivAt (ev p) (ev (pder p) x) x := by
  induction p with
  | nil =>
    have e : ev [] = fun _ => (0 : ℝ) := by funext y; rfl
    rw [e]; exact hasDerivAt_const x (0 : ℝ)
  | cons a p ih =>
    have h := ((hasDerivAt_id x).mul ih).const_add (a : ℝ)
    have e1 : (fun y => (a : ℝ) + ((id : ℝ → ℝ) * ev p) y) = ev (a :: p) := by
      funext y; simp only [ev, Pi.mul_apply, id_eq]
    have e2 : (1 * ev p x + id x * ev (pder p) x) = ev (pder (a :: p)) x := by
      simp only [pder, ev_padd, ev, id_eq]; push_cast; ring
    rw [e1, e2] at h
    exact h

theorem continuous_ev (p : List ℚ) : Continuous (ev p) :=
  continuous_iff_continuousAt.2 fun x => (hasDerivAt_ev p x).continuousAt

def pbnd : List ℚ → ℚ → ℚ
  | [], _ => 0
  | a :: p, d => qabs a + d * pbnd p d

theorem abs_ev_le (p : List ℚ) (d : ℚ) (t : ℝ) (ht : |t| ≤ d) : |ev p t| ≤ (pbnd p d : ℝ) := by
  have hd : (0 : ℝ) ≤ d := (abs_nonneg t).trans ht
  induction p with
  | nil => simp [ev, pbnd]
  | cons a p ih =>
    simp only [ev, pbnd]
    push_cast
    rw [qabs_cast]
    calc |(a : ℝ) + t * ev p t| ≤ |(a : ℝ)| + |t * ev p t| := abs_add_le _ _
      _ = |(a : ℝ)| + |t| * |ev p t| := by rw [abs_mul]
      _ ≤ |(a : ℝ)| + (d : ℝ) * (pbnd p d : ℝ) :=
          add_le_add le_rfl (mul_le_mul ht ih (abs_nonneg _) hd)

def qpow (q : ℚ) : ℕ → ℚ
  | 0 => 1
  | n + 1 => q * qpow q n

theorem qpow_cast (q : ℚ) (n : ℕ) : ((qpow q n : ℚ) : ℝ) = (q : ℝ) ^ n := by
  induction n with
  | zero => simp [qpow]
  | succ n ih => simp only [qpow]; push_cast; rw [ih]; ring

def rnd (q : ℚ) : ℚ := ((q.num * 256 / (q.den : ℤ) : ℤ) : ℚ) / 256

/-! ## exp bounds -/

def expP5 : List ℚ := [1, 1, 1/2, 1/6, 1/24]

theorem exp_tm5 (x : ℝ) (hx : |x| ≤ 1) : |Real.exp x - ev expP5 x| ≤ |x| ^ 5 * (1 / 100) := by
  have h := Real.exp_bound hx (n := 5) (by norm_num)
  have e : ev expP5 x = ∑ i ∈ Finset.range 5, x ^ i / (Nat.factorial i : ℝ) := by
    simp only [expP5, ev, Finset.sum_range_succ, Finset.sum_range_zero]
    norm_num [Nat.factorial] <;> ring
  rw [e]
  refine h.trans (le_of_eq ?_)
  norm_num [Nat.factorial]

def expS14 : List ℚ := [1, 1, 1/2, 1/6, 1/24, 1/120, 1/720, 1/5040, 1/40320, 1/362880,
  1/3628800, 1/39916800, 1/479001600, 1/6227020800]

theorem exp_tm14 (x : ℝ) (hx : |x| ≤ 1) :
    |Real.exp x - ev expS14 x| ≤ |x| ^ 14 * (15 / 1220496076800) := by
  have h := Real.exp_bound hx (n := 14) (by norm_num)
  have e : ev expS14 x = ∑ i ∈ Finset.range 14, x ^ i / (Nat.factorial i : ℝ) := by
    simp only [expS14, ev, Finset.sum_range_succ, Finset.sum_range_zero]
    norm_num [Nat.factorial] <;> ring
  rw [e]
  refine h.trans (le_of_eq ?_)
  norm_num [Nat.factorial]

def eS (y : ℚ) : ℚ := evq expS14 y
def eR (y : ℚ) : ℚ := qpow (qabs y) 14 * (15 / 1220496076800)
def expLo (x : ℚ) : ℚ := qpow (eS (x / 8) - eR (x / 8)) 8
def expHi (x : ℚ) : ℚ := qpow (eS (x / 8) + eR (x / 8)) 8

theorem exp_enc (x : ℚ) (h1 : qabs (x / 8) ≤ 1) (h2 : 0 ≤ eS (x / 8) - eR (x / 8)) :
    ((expLo x : ℚ) : ℝ) ≤ Real.exp x ∧ Real.exp x ≤ ((expHi x : ℚ) : ℝ) := by
  have hc : ((x / 8 : ℚ) : ℝ) = (x : ℝ) / 8 := by push_cast; ring
  have hy1 : |(x : ℝ) / 8| ≤ 1 := by rw [← hc, ← qabs_cast]; exact_mod_cast h1
  have hb := exp_tm14 _ hy1
  have hS : ((eS (x / 8) : ℚ) : ℝ) = ev expS14 ((x : ℝ) / 8) := by unfold eS; rw [evq_cast, hc]
  have hR : ((eR (x / 8) : ℚ) : ℝ) = |(x : ℝ) / 8| ^ 14 * (15 / 1220496076800) := by
    unfold eR; rw [Rat.cast_mul, qpow_cast, qabs_cast, hc]; push_cast; ring
  have hx : Real.exp x = Real.exp ((x : ℝ) / 8) ^ 8 := by
    rw [← Real.exp_nat_mul]; congr 1; push_cast; ring
  have hlo : ((eS (x / 8) : ℚ) : ℝ) - ((eR (x / 8) : ℚ) : ℝ) ≤ Real.exp ((x : ℝ) / 8) := by
    rw [hS, hR]; linarith [(abs_le.mp hb).1]
  have hhi : Real.exp ((x : ℝ) / 8) ≤ ((eS (x / 8) : ℚ) : ℝ) + ((eR (x / 8) : ℚ) : ℝ) := by
    rw [hS, hR]; linarith [(abs_le.mp hb).2]
  have h2' : (0 : ℝ) ≤ ((eS (x / 8) : ℚ) : ℝ) - ((eR (x / 8) : ℚ) : ℝ) := by
    have h3 : ((0 : ℚ) : ℝ) ≤ ((eS (x / 8) - eR (x / 8) : ℚ) : ℝ) := Rat.cast_le.mpr h2
    push_cast at h3; linarith
  constructor
  · unfold expLo; rw [qpow_cast, hx, Rat.cast_sub]; exact pow_le_pow_left₀ h2' hlo 8
  · unfold expHi; rw [qpow_cast, hx, Rat.cast_add]
    exact pow_le_pow_left₀ (Real.exp_pos _).le hhi 8

/-! ## Algebra for a cell -/

theorem am2 {a b A B : ℝ} (ha : |a| ≤ A) (hb : |b| ≤ B) : |a * b| ≤ A * B := by
  rw [abs_mul]; exact mul_le_mul ha hb (abs_nonneg _) ((abs_nonneg _).trans ha)

theorem am3 {a b c A B C : ℝ} (ha : |a| ≤ A) (hb : |b| ≤ B) (hc : |c| ≤ C) :
    |a * b * c| ≤ A * B * C := am2 (am2 ha hb) hc

theorem alg (c1' c1 e1 c2' c2 e2 Fv Gv Sv X Y Z eL eH bF bG bS err rho Mv : ℝ)
    (hc1 : |c1' - c1| ≤ e1) (hc2 : |c2' - c2| ≤ e2)
    (hF : |Fv| ≤ bF) (hG : |Gv| ≤ bG) (hSv : |Sv| ≤ bS)
    (hY : |Y - Sv| ≤ err) (hZ : |Z - 1| ≤ 2 * rho)
    (hXL : eL ≤ X) (hXH : X ≤ eH) (heL : 0 ≤ eL) (hY0 : 0 ≤ Y) (hZ0 : 0 ≤ Z)
    (hM : Mv = c1 * ((eL + eH) / 2) * (Fv * Sv) + c2 * Gv) :
    |c1' * Fv * (X * Y * Z) + c2' * Gv| ≤ |Mv| + (e1 * bF * (eH * (bS + err) * (1 + 2 * rho)) +
      |c1| * bF * (eH * (bS + err) * (2 * rho) + (eH - eL) / 2 * (bS + err) + (eL + eH) / 2 * err) +
      e2 * bG) := by
  have hX0 : 0 ≤ X := heL.trans hXL
  have hYb : Y ≤ bS + err := by
    have h1 := abs_le.mp hY; have h2 := abs_le.mp hSv; linarith
  have hZb : Z ≤ 1 + 2 * rho := by have h1 := abs_le.mp hZ; linarith
  have hE : |X * Y * Z| ≤ eH * (bS + err) * (1 + 2 * rho) := by
    rw [abs_of_nonneg (mul_nonneg (mul_nonneg hX0 hY0) hZ0)]
    exact mul_le_mul (mul_le_mul hXH hYb hY0 (hX0.trans hXH)) hZb hZ0
      (mul_nonneg (hX0.trans hXH) (hY0.trans hYb))
  have hD : |X * Y * Z - (eL + eH) / 2 * Sv| ≤
      eH * (bS + err) * (2 * rho) + (eH - eL) / 2 * (bS + err) + (eL + eH) / 2 * err := by
    have e : X * Y * Z - (eL + eH) / 2 * Sv =
        X * Y * (Z - 1) + (X - (eL + eH) / 2) * Y + (eL + eH) / 2 * (Y - Sv) := by ring
    rw [e]
    have h1 : |X * Y * (Z - 1)| ≤ eH * (bS + err) * (2 * rho) :=
      am3 (by rw [abs_of_nonneg hX0]; exact hXH) (by rw [abs_of_nonneg hY0]; exact hYb) hZ
    have h2 : |(X - (eL + eH) / 2) * Y| ≤ (eH - eL) / 2 * (bS + err) :=
      am2 (by rw [abs_le]; constructor <;> linarith) (by rw [abs_of_nonneg hY0]; exact hYb)
    have h3 : |(eL + eH) / 2 * (Y - Sv)| ≤ (eL + eH) / 2 * err :=
      am2 (le_of_eq (abs_of_nonneg (by linarith))) hY
    have h4 := abs_add_le (X * Y * (Z - 1) + (X - (eL + eH) / 2) * Y) ((eL + eH) / 2 * (Y - Sv))
    have h5 := abs_add_le (X * Y * (Z - 1)) ((X - (eL + eH) / 2) * Y)
    linarith
  have e : c1' * Fv * (X * Y * Z) + c2' * Gv = Mv + (c1' - c1) * Fv * (X * Y * Z) +
      c1 * Fv * (X * Y * Z - (eL + eH) / 2 * Sv) + (c2' - c2) * Gv := by rw [hM]; ring
  rw [e]
  have k1 := am3 hc1 hF hE
  have k2 := am3 (le_refl |c1|) hF hD
  have k3 := am2 hc2 hG
  have t1 := abs_add_le (Mv + (c1' - c1) * Fv * (X * Y * Z) +
    c1 * Fv * (X * Y * Z - (eL + eH) / 2 * Sv)) ((c2' - c2) * Gv)
  have t2 := abs_add_le (Mv + (c1' - c1) * Fv * (X * Y * Z))
    (c1 * Fv * (X * Y * Z - (eL + eH) / 2 * Sv))
  have t3 := abs_add_le Mv ((c1' - c1) * Fv * (X * Y * Z))
  linarith

/-! ## The cell checker -/

def cX (r : List ℚ) (m : ℚ) : ℚ := rnd (evq (pshift r m) 0)
def cDD (r : List ℚ) (m : ℚ) : List ℚ := padd (pshift r m) [-(cX r m)]
def cSd (r : List ℚ) (m : ℚ) : List ℚ := pcomp expP5 (cDD r m)
def cErr (r : List ℚ) (m d : ℚ) : ℚ := qpow (pbnd (cDD r m) d) 5 * (1 / 100)
def cMain (f g r : List ℚ) (c1 c2 m : ℚ) : List ℚ :=
  padd (psmul (c1 * ((expLo (cX r m) + expHi (cX r m)) / 2)) (pmul (pshift f m) (cSd r m)))
    (psmul c2 (pshift g m))
def cExtra (f g r : List ℚ) (c1 e1 e2 rho m d : ℚ) : ℚ :=
  e1 * pbnd (pshift f m) d * (expHi (cX r m) * (pbnd (cSd r m) d + cErr r m d) * (1 + 2 * rho)) +
  qabs c1 * pbnd (pshift f m) d * (expHi (cX r m) * (pbnd (cSd r m) d + cErr r m d) * (2 * rho) +
     (expHi (cX r m) - expLo (cX r m)) / 2 * (pbnd (cSd r m) d + cErr r m d) +
     (expLo (cX r m) + expHi (cX r m)) / 2 * cErr r m d) +
  e2 * pbnd (pshift g m) d

def cellOK (f g r tol : List ℚ) (c1 e1 c2 e2 rho l h : ℚ) : Bool :=
  decide (0 ≤ h) && decide (pbnd (cDD r (l + h / 2)) (h / 2) ≤ 1) && decide (rho ≤ 1) &&
  decide (qabs (cX r (l + h / 2) / 8) ≤ 1) &&
  decide (0 ≤ eS (cX r (l + h / 2) / 8) - eR (cX r (l + h / 2) / 8)) &&
  decide (pbnd (cMain f g r c1 c2 (l + h / 2)) (h / 2) +
    cExtra f g r c1 e1 e2 rho (l + h / 2) (h / 2) ≤ evq tol l)

theorem cellOK_sound (f g r tol : List ℚ) (c1 e1 c2 e2 rho l h : ℚ)
    (hok : cellOK f g r tol c1 e1 c2 e2 rho l h = true)
    (u : ℝ) (hu1 : (l : ℝ) ≤ u) (hu2 : u ≤ (l : ℝ) + h)
    (c1' c2' ρ : ℝ) (hc1 : |c1' - c1| ≤ e1) (hc2 : |c2' - c2| ≤ e2) (hρ : |ρ| ≤ rho) :
    |c1' * ev f u * Real.exp (ev r u + ρ) + c2' * ev g u| ≤ (evq tol l : ℝ) := by
  simp only [cellOK, Bool.and_eq_true, decide_eq_true_eq] at hok
  obtain ⟨⟨⟨⟨⟨_, hdB⟩, hrho⟩, hx8⟩, hSR⟩, hfin⟩ := hok
  generalize hm : l + h / 2 = m at hdB hx8 hSR hfin
  generalize hd : h / 2 = d at hdB hfin
  have hmR : (m : ℝ) = l + h / 2 := by rw [← hm]; simp
  have hdR : (d : ℝ) = h / 2 := by rw [← hd]; simp
  obtain ⟨t, htdef⟩ : ∃ t : ℝ, t = u - m := ⟨_, rfl⟩
  have ht : |t| ≤ (d : ℝ) := by
    rw [abs_le]; constructor <;> linarith
  have hu : u = (m : ℝ) + t := by linarith
  have hFv : ev f u = ev (pshift f m) t := by rw [ev_pshift, ← hu]
  have hGv : ev g u = ev (pshift g m) t := by rw [ev_pshift, ← hu]
  have hDv : ev (cDD r m) t = ev r u - (cX r m : ℝ) := by
    simp only [cDD, ev_padd, ev_pshift, ev]; rw [← hu]; push_cast; ring
  have hexp : Real.exp (ev r u + ρ) =
      Real.exp (cX r m) * Real.exp (ev (cDD r m) t) * Real.exp ρ := by
    rw [← Real.exp_add, ← Real.exp_add, hDv]; congr 1; ring
  have hDb : |ev (cDD r m) t| ≤ 1 := by
    have h1 := abs_ev_le (cDD r m) d t ht
    have h2 : ((pbnd (cDD r m) d : ℚ) : ℝ) ≤ 1 := by exact_mod_cast hdB
    linarith
  have hY : |Real.exp (ev (cDD r m) t) - ev (cSd r m) t| ≤ (cErr r m d : ℝ) := by
    have h1 := exp_tm5 _ hDb
    rw [cSd, ev_pcomp]
    refine h1.trans ?_
    rw [cErr, Rat.cast_mul, qpow_cast]
    have h2 : |ev (cDD r m) t| ^ 5 ≤ ((pbnd (cDD r m) d : ℚ) : ℝ) ^ 5 :=
      pow_le_pow_left₀ (abs_nonneg _) (abs_ev_le _ _ _ ht) 5
    have h3 : ((1 / 100 : ℚ) : ℝ) = 1 / 100 := by norm_num
    rw [h3]
    exact mul_le_mul_of_nonneg_right h2 (by norm_num)
  have hZ : |Real.exp ρ - 1| ≤ 2 * (rho : ℝ) := by
    have h1 : |ρ| ≤ 1 := hρ.trans (by exact_mod_cast hrho)
    have h2 := Real.abs_exp_sub_one_le h1
    linarith
  obtain ⟨hXL, hXH⟩ := exp_enc (cX r m) hx8 hSR
  have heL0 : (0 : ℝ) ≤ (expLo (cX r m) : ℝ) := by
    unfold expLo; rw [qpow_cast]; apply pow_nonneg; exact_mod_cast hSR
  have hM : ev (cMain f g r c1 c2 m) t = (c1 : ℝ) *
      (((expLo (cX r m) : ℝ) + (expHi (cX r m) : ℝ)) / 2) *
      (ev (pshift f m) t * ev (cSd r m) t) + (c2 : ℝ) * ev (pshift g m) t := by
    simp only [cMain, ev_padd, ev_psmul, ev_pmul]; push_cast; ring
  have key := alg c1' c1 e1 c2' c2 e2 (ev (pshift f m) t) (ev (pshift g m) t) (ev (cSd r m) t)
    (Real.exp (cX r m)) (Real.exp (ev (cDD r m) t)) (Real.exp ρ) (expLo (cX r m)) (expHi (cX r m))
    (pbnd (pshift f m) d) (pbnd (pshift g m) d) (pbnd (cSd r m) d) (cErr r m d) rho
    (ev (cMain f g r c1 c2 m) t)
    hc1 hc2 (abs_ev_le _ _ _ ht) (abs_ev_le _ _ _ ht) (abs_ev_le _ _ _ ht) hY hZ hXL hXH heL0
    (Real.exp_pos _).le (Real.exp_pos _).le hM
  have hMb := abs_ev_le (cMain f g r c1 c2 m) d t ht
  have hfinR : (((pbnd (cMain f g r c1 c2 m) d + cExtra f g r c1 e1 e2 rho m d : ℚ)) : ℝ) ≤
      (evq tol l : ℝ) := by exact_mod_cast hfin
  simp only [cExtra] at hfinR
  push_cast [qabs_cast] at hfinR
  rw [hFv, hGv, hexp]
  linarith

def chk (f g r tol : List ℚ) (c1 e1 c2 e2 rho h : ℚ) : ℚ → ℕ → Bool
  | _, 0 => true
  | l, n + 1 => cellOK f g r tol c1 e1 c2 e2 rho l h && chk f g r tol c1 e1 c2 e2 rho h (l + h) n

theorem chk_succ (f g r tol : List ℚ) (c1 e1 c2 e2 rho h l : ℚ) (n : ℕ) :
    chk f g r tol c1 e1 c2 e2 rho h l (n + 1) =
      (cellOK f g r tol c1 e1 c2 e2 rho l h && chk f g r tol c1 e1 c2 e2 rho h (l + h) n) := rfl

theorem chk_sound (f g r tol : List ℚ) (c1 e1 c2 e2 rho h : ℚ) (hh : 0 ≤ h) (N : ℕ) :
    ∀ l : ℚ, chk f g r tol c1 e1 c2 e2 rho h l (N + 1) = true →
    ∀ u : ℝ, (l : ℝ) ≤ u → u ≤ (l : ℝ) + ((N : ℝ) + 1) * h →
    ∀ c1' c2' ρ : ℝ, |c1' - c1| ≤ e1 → |c2' - c2| ≤ e2 → |ρ| ≤ rho →
    ∃ l' : ℚ, (l : ℝ) ≤ l' ∧ (l' : ℝ) ≤ u ∧
      |c1' * ev f u * Real.exp (ev r u + ρ) + c2' * ev g u| ≤ (evq tol l' : ℝ) := by
  induction N with
  | zero =>
    intro l hc u h1 h2 c1' c2' ρ hc1 hc2 hρ
    rw [chk_succ] at hc
    simp only [chk, Bool.and_true] at hc
    exact ⟨l, le_rfl, h1, cellOK_sound f g r tol c1 e1 c2 e2 rho l h hc u h1
      (by simpa using h2) c1' c2' ρ hc1 hc2 hρ⟩
  | succ n ih =>
    intro l hc u h1 h2 c1' c2' ρ hc1 hc2 hρ
    rw [chk_succ, Bool.and_eq_true] at hc
    by_cases hu : u ≤ (l : ℝ) + h
    · exact ⟨l, le_rfl, h1, cellOK_sound f g r tol c1 e1 c2 e2 rho l h hc.1 u h1 hu
        c1' c2' ρ hc1 hc2 hρ⟩
    · have hu' : (l : ℝ) + h < u := not_le.mp hu
      have hh' : (0 : ℝ) ≤ h := by exact_mod_cast hh
      obtain ⟨l', h1', h2', h3'⟩ := ih (l + h) hc.2 u (by push_cast; linarith)
        (by push_cast at h2 ⊢; linarith) c1' c2' ρ hc1 hc2 hρ
      refine ⟨l', ?_, h2', h3'⟩
      push_cast at h1'; linarith

def pcell (p : List ℚ) (c l h : ℚ) : Bool :=
  match pshift p (l + h / 2) with
  | [] => decide (0 ≤ c)
  | a :: q => decide (a + h / 2 * pbnd q (h / 2) ≤ c)

theorem pcell_sound (p : List ℚ) (c l h : ℚ) (hok : pcell p c l h = true) (u : ℝ)
    (hu1 : (l : ℝ) ≤ u) (hu2 : u ≤ (l : ℝ) + h) : ev p u ≤ c := by
  have ht : |u - ((l + h / 2 : ℚ) : ℝ)| ≤ ((h / 2 : ℚ) : ℝ) := by
    rw [abs_le]; push_cast; constructor <;> linarith
  have e : ev p u = ev (pshift p (l + h / 2)) (u - ((l + h / 2 : ℚ) : ℝ)) := by
    rw [ev_pshift]; congr 1; ring
  rw [e]
  unfold pcell at hok
  revert hok
  cases pshift p (l + h / 2) with
  | nil =>
    intro hok
    simp only [decide_eq_true_eq] at hok
    simp only [ev]; exact_mod_cast hok
  | cons a q =>
    intro hok
    simp only [decide_eq_true_eq] at hok
    simp only [ev]
    have h1 := abs_ev_le q (h / 2) _ ht
    have h2 : (u - ((l + h / 2 : ℚ) : ℝ)) * ev q (u - ((l + h / 2 : ℚ) : ℝ)) ≤
        ((h / 2 : ℚ) : ℝ) * (pbnd q (h / 2) : ℝ) := by
      refine (le_abs_self _).trans ?_
      rw [abs_mul]; exact mul_le_mul ht h1 (abs_nonneg _) ((abs_nonneg _).trans ht)
    have h3 : ((a + h / 2 * pbnd q (h / 2) : ℚ) : ℝ) ≤ c := by exact_mod_cast hok
    push_cast at h3 h2 ⊢
    linarith

def pchk (p : List ℚ) (c h : ℚ) : ℚ → ℕ → Bool
  | _, 0 => true
  | l, n + 1 => pcell p c l h && pchk p c h (l + h) n

theorem pchk_succ (p : List ℚ) (c h l : ℚ) (n : ℕ) :
    pchk p c h l (n + 1) = (pcell p c l h && pchk p c h (l + h) n) := rfl

theorem pchk_sound (p : List ℚ) (c h : ℚ) (N : ℕ) :
    ∀ l : ℚ, pchk p c h l (N + 1) = true → ∀ u : ℝ, (l : ℝ) ≤ u →
      u ≤ (l : ℝ) + ((N : ℝ) + 1) * h → ev p u ≤ c := by
  induction N with
  | zero =>
    intro l hc u h1 h2
    rw [pchk_succ] at hc
    simp only [pchk, Bool.and_true] at hc
    exact pcell_sound p c l h hc u h1 (by simpa using h2)
  | succ n ih =>
    intro l hc u h1 h2
    rw [pchk_succ, Bool.and_eq_true] at hc
    by_cases hu : u ≤ (l : ℝ) + h
    · exact pcell_sound p c l h hc.1 u h1 hu
    · have hu' : (l : ℝ) + h < u := not_le.mp hu
      exact ih (l + h) hc.2 u (by push_cast; linarith) (by push_cast at h2 ⊢; linarith)

/-! ## Data and kernel-checked numerics -/

def Pq : List ℚ := [0, 1 + 8615379/67108864, 0, -3155179/8388608, 0, 15145135/134217728, 0,
  -14425063/536870912, 0, 5597941/1073741824, 0, -440937/536870912, 0, 5829813/68719476736]
def pl : List ℚ := [1 + 5270561/8388608, 7686591/8388608, 5143683/33554432, -4604081/134217728,
  11305995/2147483648, -16081081/34359738368, 2257551/137438953472]
def qq : List ℚ := 0 :: pl
def r0L : List ℚ := padd [0, 0, 1] (psmul (-(287209/414355)) qq)
def wl : List ℚ := [1, 0, 1, 0, 1/2, 0, 1/6, 0, 1/24, 0, 1/120, 0, 1/720, 0, 1/5040, 0,
  1/40320, 0, 1/362880, 0, 1/3628800, 0, 1/39916800]
def tolL : List ℚ := psmul (25/10000000) wl

theorem chkQ1 : pchk qq 25 (1 / 8) 1 20 = true := by decide +kernel
theorem chkQ2 : pchk (psmul (-1) qq) 0 (1 / 8) 1 20 = true := by decide +kernel
theorem chkQ3 : pchk (psmul (-1) pl) (-11 / 2) (1 / 4) (7 / 2) 106 = true := by decide +kernel
theorem chkS : chk [1] (pder Pq) [0, 0, -1] [13 / 1000000] (-(11283791671 / 10000000000))
    (1 / 1000000000) 1 0 0 (251 / 2000) 0 8 = true := by decide +kernel
theorem chkL : chk (pder qq) [1] r0L tolL (287209 / 414355) (1 / 10000000000)
    (-(11283791671 / 10000000000)) (1 / 1000000000) (25 / 10000000000) (1 / 8) 1 20 = true := by
  decide +kernel

/-! ## erf facts -/

noncomputable def kk : ℝ := 2 / Real.sqrt Real.pi
noncomputable def gI (x : ℝ) : ℝ := ∫ t in (0 : ℝ)..x, Real.exp (-t ^ 2)

theorem erf_eq (x : ℝ) : VoltaChallenge.erf x = kk * gI x := rfl

theorem cont_g : Continuous (fun t : ℝ => Real.exp (-t ^ 2)) := by fun_prop

theorem gI_sub (x y : ℝ) : gI y - gI x = ∫ t in x..y, Real.exp (-t ^ 2) := by
  unfold gI
  exact intervalIntegral.integral_interval_sub_left (cont_g.intervalIntegrable _ _)
    (cont_g.intervalIntegrable _ _)

theorem gI_mono (x y : ℝ) (h : x ≤ y) : 0 ≤ gI y - gI x ∧ gI y - gI x ≤ y - x := by
  rw [gI_sub]
  constructor
  · exact intervalIntegral.integral_nonneg h (fun t _ => (Real.exp_pos _).le)
  · have h2 := intervalIntegral.integral_mono_on (μ := MeasureTheory.volume)
      (f := fun t => Real.exp (-t ^ 2))
      (g := fun _ => (1 : ℝ)) h (cont_g.intervalIntegrable x y)
      (continuous_const.intervalIntegrable (μ := MeasureTheory.volume) x y) (fun t _ => by
        show Real.exp (-t ^ 2) ≤ 1
        rw [← Real.exp_zero]; exact Real.exp_le_exp.mpr (by nlinarith [sq_nonneg t]))
    simpa using h2

theorem sqrtpi_bounds : (1.7724538509 : ℝ) < Real.sqrt Real.pi ∧
    Real.sqrt Real.pi < 1.7724538510 := by
  have hp1 := Real.pi_gt_d20
  have hp2 := Real.pi_lt_d20
  constructor
  · rw [Real.lt_sqrt (by norm_num)]; norm_num at hp1 ⊢; linarith
  · rw [Real.sqrt_lt' (by norm_num)]; norm_num at hp2 ⊢; linarith

theorem kk_pos : 0 < kk := by
  unfold kk; have := sqrtpi_bounds.1; positivity

theorem kk_near : |kk - 11283791671 / 10000000000| ≤ 1 / 1000000000 := by
  obtain ⟨h1, h2⟩ := sqrtpi_bounds
  have hs : 0 < Real.sqrt Real.pi := by linarith
  unfold kk
  rw [abs_le]; constructor
  · rw [le_sub_iff_add_le, le_div_iff₀ hs]; nlinarith
  · rw [sub_le_iff_le_add, div_le_iff₀ hs]; nlinarith

theorem kk_hi : kk ≤ 11283791681 / 10000000000 := by
  have h := kk_near; rw [abs_le] at h; linarith [h.2]

theorem erf_neg (x : ℝ) : VoltaChallenge.erf (-x) = - VoltaChallenge.erf x := by
  rw [erf_eq, erf_eq]
  have h := intervalIntegral.integral_comp_neg (a := 0) (b := x)
    (f := fun t : ℝ => Real.exp (-t ^ 2))
  simp only [neg_sq, neg_zero] at h
  have h2 : gI (-x) = - gI x := by
    unfold gI
    rw [intervalIntegral.integral_symm, h]
  rw [h2]; ring

theorem erf_nonneg (y : ℝ) (hy : 0 ≤ y) : 0 ≤ VoltaChallenge.erf y := by
  rw [erf_eq]
  have h := (gI_mono 0 y hy).1
  have h0 : gI 0 = 0 := by simp [gI]
  rw [h0, sub_zero] at h
  exact mul_nonneg kk_pos.le h

theorem integ_g (c : ℝ) : IntegrableOn (fun t : ℝ => Real.exp (-t ^ 2)) (Ioi c) := by
  have h := (integrable_exp_neg_mul_sq (b := 1) one_pos).integrableOn (s := Ioi c)
  simpa using h

noncomputable def tailI (y : ℝ) : ℝ := ∫ t in Ioi y, Real.exp (-t ^ 2)

theorem erf_tail (y : ℝ) (hy : 0 ≤ y) : VoltaChallenge.erf y = 1 - kk * tailI y := by
  have h1 := intervalIntegral.integral_Ioi_sub_Ioi (integ_g 0) hy
  have h2 : ∫ t in Ioi (0 : ℝ), Real.exp (-t ^ 2) = Real.sqrt Real.pi / 2 := by
    have := integral_gaussian_Ioi 1
    simpa using this
  rw [erf_eq]; unfold gI tailI
  rw [← h1, h2]
  unfold kk
  have hs : Real.sqrt Real.pi ≠ 0 := ne_of_gt (Real.sqrt_pos.mpr Real.pi_pos)
  rw [mul_sub]
  congr 1
  field_simp

theorem tail_nonneg (y : ℝ) : 0 ≤ tailI y :=
  setIntegral_nonneg measurableSet_Ioi (fun t _ => (Real.exp_pos _).le)

theorem tail_le (y : ℝ) (hy : 0 < y) : tailI y ≤ Real.exp (-y ^ 2) / y := by
  have hint := integrableOn_exp_mul_Ioi (a := -y) (by linarith) y
  have hval := integral_exp_mul_Ioi (a := -y) (by linarith) y
  unfold tailI
  calc ∫ t in Ioi y, Real.exp (-t ^ 2) ≤ ∫ t in Ioi y, Real.exp (-y * t) := by
        apply setIntegral_mono_on (integ_g y) hint measurableSet_Ioi
        intro t ht
        apply Real.exp_le_exp.mpr
        have : y < t := ht
        nlinarith
    _ = Real.exp (-y ^ 2) / y := by
        rw [hval, show -y * y = -y ^ 2 by ring, neg_div_neg_eq]

/-! ## small branch -/

theorem G_bound (x : ℝ) (hx0 : 0 ≤ x) (hx1 : x ≤ 251 / 250) :
    |ev Pq x - VoltaChallenge.erf x| ≤ 13 / 1000000 * x := by
  have hP : ev Pq x = ∫ t in (0 : ℝ)..x, ev (pder Pq) t := by
    rw [intervalIntegral.integral_eq_sub_of_hasDerivAt (fun t _ => hasDerivAt_ev Pq t)
      ((continuous_ev _).intervalIntegrable _ _)]
    have h0 : ev Pq 0 = 0 := by simp [ev, Pq]
    rw [h0, sub_zero]
  have hE : VoltaChallenge.erf x = ∫ t in (0 : ℝ)..x, kk * Real.exp (-t ^ 2) := by
    rw [intervalIntegral.integral_const_mul]; rfl
  have hc2 : Continuous fun t : ℝ => kk * Real.exp (-t ^ 2) := continuous_const.mul cont_g
  rw [hP, hE, ← intervalIntegral.integral_sub ((continuous_ev _).intervalIntegrable _ _)
    (hc2.intervalIntegrable _ _), ← Real.norm_eq_abs]
  refine (intervalIntegral.norm_integral_le_of_norm_le_const (C := 13 / 1000000) ?_).trans
    (le_of_eq ?_)
  · intro t ht
    rw [Set.uIoc_of_le hx0] at ht
    obtain ⟨ht1, ht2⟩ := ht
    obtain ⟨l', _, _, hl⟩ := chk_sound [1] (pder Pq) [0, 0, -1] [13 / 1000000]
      (-(11283791671 / 10000000000)) (1 / 1000000000) 1 0 0 (251 / 2000) (by norm_num) 7 0 chkS t
      (by push_cast; linarith) (by push_cast; linarith) (-kk) 1 0
      (by
        push_cast
        have := kk_near
        rw [abs_le] at this ⊢; constructor <;> linarith [this.1, this.2])
      (by simp) (by simp)
    have e1 : ev [1] t = 1 := by simp [ev]
    have e2 : ev [0, 0, -1] t + 0 = -t ^ 2 := by simp only [ev]; push_cast; ring
    have e3 : ((evq [13 / 1000000] l' : ℚ) : ℝ) = 13 / 1000000 := by norm_num [evq]
    rw [e1, e2, e3] at hl
    rw [Real.norm_eq_abs]
    calc |ev (pder Pq) t - kk * Real.exp (-t ^ 2)| =
        |-kk * 1 * Real.exp (-t ^ 2) + 1 * ev (pder Pq) t| := by congr 1; ring
      _ ≤ 13 / 1000000 := hl
  · rw [sub_zero, abs_of_nonneg hx0]

/-! ## large branch -/

theorem wl_le (x : ℝ) : ev wl x ≤ Real.exp (x ^ 2) := by
  have h := Real.sum_le_exp_of_nonneg (sq_nonneg x) 12
  have e : ev wl x = ∑ i ∈ Finset.range 12, (x ^ 2) ^ i / (Nat.factorial i : ℝ) := by
    simp only [wl, ev, Finset.sum_range_succ, Finset.sum_range_zero]
    norm_num [Nat.factorial] <;> ring
  rw [e]; exact h

theorem log2_lo : (6931 / 10000 : ℝ) ≤ Real.log 2 := by
  have h := Real.log_two_near_10
  rw [abs_le] at h
  linarith [h.1]

theorem Hp_bound (t : ℝ) (ht1 : 1 ≤ t) (ht2 : t ≤ 7 / 2) :
    |Real.exp (-(Real.log 2 * ev qq t)) * (Real.log 2 * ev (pder qq) t) -
      kk * Real.exp (-t ^ 2)| ≤ 25 / 10000000 := by
  have hq1 := pchk_sound qq 25 (1 / 8) 19 1 chkQ1 t (by push_cast; linarith)
    (by push_cast; linarith)
  have hq2 := pchk_sound (psmul (-1) qq) 0 (1 / 8) 19 1 chkQ2 t
    (by push_cast; linarith) (by push_cast; linarith)
  rw [ev_psmul] at hq2
  push_cast at hq1 hq2
  have hqa : |ev qq t| ≤ 25 := by rw [abs_le]; constructor <;> linarith
  have hL := Real.log_two_near_10
  have hρ : |-(Real.log 2 - 287209 / 414355) * ev qq t| ≤ ((25 / 10000000000 : ℚ) : ℝ) := by
    rw [abs_mul, abs_neg]
    have h1 : |Real.log 2 - 287209 / 414355| * |ev qq t| ≤ 1 / 10 ^ 10 * 25 :=
      mul_le_mul hL hqa (abs_nonneg _) (by norm_num)
    push_cast
    linarith
  obtain ⟨l', hl1, _, hl⟩ := chk_sound (pder qq) [1] r0L tolL (287209 / 414355)
    (1 / 10000000000) (-(11283791671 / 10000000000)) (1 / 1000000000) (25 / 10000000000) (1 / 8)
    (by norm_num) 19 1 chkL t (by push_cast; linarith) (by push_cast; linarith)
    (Real.log 2) (-kk) _
    (by push_cast; linarith [hL])
    (by
      push_cast
      have := kk_near
      rw [abs_le] at this ⊢; constructor <;> linarith [this.1, this.2])
    hρ
  have e1 : ev r0L t + -(Real.log 2 - 287209 / 414355) * ev qq t =
      t ^ 2 - Real.log 2 * ev qq t := by
    simp only [r0L, ev_padd, ev_psmul, ev]; push_cast; ring
  have e2 : ev [1] t = 1 := by simp [ev]
  rw [e1, e2] at hl
  have hl0 : (1 : ℝ) ≤ l' := by exact_mod_cast hl1
  have hw : ((evq tolL l' : ℚ) : ℝ) ≤ 25 / 10000000 * Real.exp (t ^ 2) := by
    rw [evq_cast, tolL, ev_psmul]
    have h1 := wl_le (l' : ℝ)
    have h2 : Real.exp ((l' : ℝ) ^ 2) ≤ Real.exp (t ^ 2) := Real.exp_le_exp.mpr (by nlinarith)
    push_cast
    nlinarith
  have hexp : Real.exp (-(Real.log 2 * ev qq t)) =
      Real.exp (-t ^ 2) * Real.exp (t ^ 2 - Real.log 2 * ev qq t) := by
    rw [← Real.exp_add]; congr 1; ring
  rw [hexp]
  have e3 : Real.exp (-t ^ 2) * Real.exp (t ^ 2 - Real.log 2 * ev qq t) *
      (Real.log 2 * ev (pder qq) t) - kk * Real.exp (-t ^ 2) = Real.exp (-t ^ 2) *
      (Real.log 2 * ev (pder qq) t * Real.exp (t ^ 2 - Real.log 2 * ev qq t) + -kk * 1) := by ring
  rw [e3, abs_mul, abs_of_pos (Real.exp_pos _)]
  have h4 : Real.exp (-t ^ 2) * Real.exp (t ^ 2) = 1 := by rw [← Real.exp_add]; simp
  have h5 := mul_le_mul_of_nonneg_left (hl.trans hw) (Real.exp_pos (-t ^ 2)).le
  nlinarith

noncomputable def x5r (u : ℝ) : ℝ := 1 - Real.exp (-(Real.log 2 * ev qq u))

theorem H_bound (u : ℝ) (hu1 : 1 ≤ u) (hu2 : u ≤ 7 / 2) :
    |(x5r (7 / 2) - VoltaChallenge.erf (7 / 2)) - (x5r u - VoltaChallenge.erf u)| ≤
      25 / 10000000 * (7 / 2 - u) := by
  have hderiv : ∀ t ∈ Set.uIcc u (7 / 2), HasDerivAt x5r
      (-(Real.exp (-(Real.log 2 * ev qq t)) * -(Real.log 2 * ev (pder qq) t))) t := by
    intro t _
    exact (((hasDerivAt_ev qq t).const_mul (Real.log 2)).neg.exp).const_sub 1
  have hcont : Continuous (fun t => -(Real.exp (-(Real.log 2 * ev qq t)) *
      -(Real.log 2 * ev (pder qq) t))) := by
    have := continuous_ev qq; have := continuous_ev (pder qq); fun_prop
  have hF := intervalIntegral.integral_eq_sub_of_hasDerivAt hderiv (hcont.intervalIntegrable _ _)
  have hc2 : Continuous fun t : ℝ => kk * Real.exp (-t ^ 2) := continuous_const.mul cont_g
  have hE : VoltaChallenge.erf (7 / 2) - VoltaChallenge.erf u =
      ∫ t in u..(7 / 2), kk * Real.exp (-t ^ 2) := by
    rw [erf_eq, erf_eq, ← mul_sub, gI_sub, intervalIntegral.integral_const_mul]
  have e : (x5r (7 / 2) - VoltaChallenge.erf (7 / 2)) - (x5r u - VoltaChallenge.erf u) =
      ∫ t in u..(7 / 2), (-(Real.exp (-(Real.log 2 * ev qq t)) * -(Real.log 2 * ev (pder qq) t)) -
        kk * Real.exp (-t ^ 2)) := by
    rw [intervalIntegral.integral_sub (hcont.intervalIntegrable _ _) (hc2.intervalIntegrable _ _),
      hF, ← hE]
    ring
  rw [e, ← Real.norm_eq_abs]
  refine (intervalIntegral.norm_integral_le_of_norm_le_const (C := 25 / 10000000) ?_).trans
    (le_of_eq ?_)
  · intro t ht
    rw [Set.uIoc_of_le hu2] at ht
    obtain ⟨ht1, ht2⟩ := ht
    rw [Real.norm_eq_abs]
    have := Hp_bound t (by linarith) ht2
    calc _ = |Real.exp (-(Real.log 2 * ev qq t)) * (Real.log 2 * ev (pder qq) t) -
          kk * Real.exp (-t ^ 2)| := by congr 1; ring
      _ ≤ _ := this
  · rw [abs_of_nonneg (by linarith)]

theorem exp_neg_nat_le (n : ℕ) : Real.exp (-(n : ℝ)) ≤ (0.3678794412 : ℝ) ^ n := by
  rw [show -(n : ℝ) = n * (-1) by ring, Real.exp_nat_mul]
  exact pow_le_pow_left₀ (Real.exp_pos _).le Real.exp_neg_one_lt_d9.le n

theorem H_U : |x5r (7 / 2) - VoltaChallenge.erf (7 / 2)| ≤ 2 / 1000000 := by
  rw [erf_tail _ (by norm_num)]
  have hT0 := tail_nonneg (7 / 2)
  have hT1 := tail_le (7 / 2) (by norm_num)
  have hq : (203 / 10 : ℝ) ≤ ev qq (7 / 2) := by norm_num [ev, qq, pl]
  have hLq : 14 ≤ Real.log 2 * ev qq (7 / 2) := by
    have := mul_le_mul log2_lo hq (by norm_num) (by linarith [log2_lo])
    linarith
  have hE1 : Real.exp (-(Real.log 2 * ev qq (7 / 2))) ≤ (0.3678794412 : ℝ) ^ 14 := by
    calc _ ≤ Real.exp (-((14 : ℕ) : ℝ)) := Real.exp_le_exp.mpr (by push_cast; linarith)
      _ ≤ _ := exp_neg_nat_le 14
  have hE3 : Real.exp (-(7 / 2 : ℝ) ^ 2) ≤ (0.3678794412 : ℝ) ^ 12 := by
    calc _ ≤ Real.exp (-((12 : ℕ) : ℝ)) := Real.exp_le_exp.mpr (by push_cast; norm_num)
      _ ≤ _ := exp_neg_nat_le 12
  have hkT : kk * tailI (7 / 2) ≤ 2 / 1000000 := by
    have hTb : tailI (7 / 2) ≤ (0.3678794412 : ℝ) ^ 12 / (7 / 2) :=
      hT1.trans (div_le_div_of_nonneg_right hE3 (by norm_num))
    calc kk * tailI (7 / 2) ≤ (11283791681 / 10000000000) * ((0.3678794412 : ℝ) ^ 12 / (7 / 2)) :=
          mul_le_mul kk_hi hTb hT0 (by norm_num)
      _ ≤ 2 / 1000000 := by norm_num
  have hkT0 : 0 ≤ kk * tailI (7 / 2) := mul_nonneg kk_pos.le hT0
  have hE0 := Real.exp_pos (-(Real.log 2 * ev qq (7 / 2)))
  have hE4 : (0.3678794412 : ℝ) ^ 14 ≤ 2 / 1000000 := by norm_num
  unfold x5r
  rw [abs_le]; constructor <;> linarith

/-! ## Putting the ranges together -/

noncomputable def aa : ℝ := 11863283 / 2 ^ 24
noncomputable def bb : ℝ := 6369051672525773 / 2 ^ 53

theorem aa_pos : 0 < aa := by unfold aa; norm_num
theorem bb_pos : 0 < bb := by unfold bb; norm_num
theorem aa_le_bb : aa ≤ bb := by unfold aa bb; norm_num
theorem bb_sub_aa : bb - aa ≤ 13 / 1000000000 := by unfold aa bb; norm_num
theorem aa_ge : (70710676 / 100000000 : ℝ) ≤ aa := by unfold aa; norm_num
theorem bb_ge : (7071 / 10000 : ℝ) ≤ bb := by unfold bb; norm_num

theorem q_lower (u : ℝ) (hu : 7 / 2 ≤ u) : 11 / 2 * u ≤ ev qq u := by
  have hp : 11 / 2 ≤ ev pl u := by
    by_cases h30 : u ≤ 30
    · have h := pchk_sound (psmul (-1) pl) (-11 / 2) (1 / 4) 105 (7 / 2) chkQ3 u
        (by push_cast; linarith) (by push_cast; linarith)
      rw [ev_psmul] at h; push_cast at h; linarith
    · have h30' : 30 < u := not_le.mp h30
      simp only [pl, ev]; push_cast
      have h5 : 0 ≤ u ^ 5 * (-16081081 / 34359738368 + 2257551 / 137438953472 * u) :=
        mul_nonneg (pow_nonneg (by linarith) 5) (by linarith)
      have h3 : 0 ≤ u ^ 3 * (-4604081 / 134217728 + 11305995 / 2147483648 * u) :=
        mul_nonneg (pow_nonneg (by linarith) 3) (by linarith)
      have h2 : 0 ≤ u ^ 2 := sq_nonneg u
      nlinarith [h5, h3, h2]
  have e : ev qq u = u * ev pl u := by simp [qq, ev]
  rw [e]
  have := mul_le_mul_of_nonneg_left hp (by linarith : (0 : ℝ) ≤ u)
  linarith

theorem tail_case (σ : ℝ) (hσ : 0 ≤ σ) (hu : 7 / 2 < σ * aa) :
    σ / 2 * |x5r (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤ 1 / 100000 := by
  have ha := aa_pos
  have hb := bb_pos
  have hy : σ * aa ≤ σ * bb := mul_le_mul_of_nonneg_left aa_le_bb hσ
  have hy0 : 0 < σ * bb := by linarith
  have hσ0 : 0 < σ := by
    rcases hσ.lt_or_eq with h | h
    · exact h
    · rw [← h, zero_mul] at hu; linarith
  rw [erf_tail _ hy0.le]
  have hT0 := tail_nonneg (σ * bb)
  have hT1 := tail_le (σ * bb) hy0
  have hq := q_lower (σ * aa) hu.le
  have hE : Real.exp (-(Real.log 2 * ev qq (σ * aa))) ≤ Real.exp (-(19 / 5) * (σ * aa)) := by
    apply Real.exp_le_exp.mpr
    have := mul_le_mul log2_lo hq (by linarith) (by linarith [log2_lo])
    nlinarith
  have hE2 : (σ * aa) * Real.exp (-(19 / 5) * (σ * aa)) ≤ 7 / 2 * (0.3678794412 : ℝ) ^ 13 := by
    have hu' := hu
    generalize σ * aa = u at hu' ⊢
    have h1 : Real.exp (-(19 / 5) * u) * Real.exp (19 / 5 * u - 133 / 10) =
        Real.exp (-(133 / 10)) := by
      rw [← Real.exp_add]; congr 1; ring
    have h2 : 19 / 5 * u - 133 / 10 + 1 ≤ Real.exp (19 / 5 * u - 133 / 10) :=
      Real.add_one_le_exp _
    have h3 : Real.exp (-(133 / 10)) ≤ (0.3678794412 : ℝ) ^ 13 := by
      calc _ ≤ Real.exp (-((13 : ℕ) : ℝ)) := Real.exp_le_exp.mpr (by push_cast; norm_num)
        _ ≤ _ := exp_neg_nat_le 13
    have hpos := Real.exp_pos (-(19 / 5) * u)
    have h4 := mul_le_mul_of_nonneg_left h2 hpos.le
    have h5 : 0 ≤ Real.exp (-(19 / 5) * u) * (u - 7 / 2) := mul_nonneg hpos.le (by linarith)
    nlinarith
  have A2 : σ / 2 * Real.exp (-(Real.log 2 * ev qq (σ * aa))) ≤ 1 / 100000 := by
    have h1 : σ / 2 * Real.exp (-(Real.log 2 * ev qq (σ * aa))) ≤
        σ / 2 * Real.exp (-(19 / 5) * (σ * aa)) := mul_le_mul_of_nonneg_left hE (by linarith)
    have hσE : 0 ≤ σ * Real.exp (-(19 / 5) * (σ * aa)) := mul_nonneg hσ (Real.exp_pos _).le
    have h2 := mul_nonneg hσE (sub_nonneg.mpr aa_ge)
    have h3 : (7 / 2 : ℝ) * (0.3678794412 : ℝ) ^ 13 ≤ 792 / 100000000 := by norm_num
    nlinarith
  have A1 : σ / 2 * (kk * tailI (σ * bb)) ≤ 1 / 100000 := by
    have hyy : 12 ≤ (σ * bb) ^ 2 := by nlinarith
    have hE3 : Real.exp (-(σ * bb) ^ 2) ≤ (0.3678794412 : ℝ) ^ 12 := by
      calc _ ≤ Real.exp (-((12 : ℕ) : ℝ)) := Real.exp_le_exp.mpr (by push_cast; linarith)
        _ ≤ _ := exp_neg_nat_le 12
    have h1 : σ * tailI (σ * bb) ≤ Real.exp (-(σ * bb) ^ 2) / bb := by
      calc σ * tailI (σ * bb) ≤ σ * (Real.exp (-(σ * bb) ^ 2) / (σ * bb)) :=
            mul_le_mul_of_nonneg_left hT1 hσ
        _ = Real.exp (-(σ * bb) ^ 2) / bb := by
            rw [← mul_div_assoc, mul_div_mul_left _ _ hσ0.ne']
    have hbE : Real.exp (-(σ * bb) ^ 2) / bb * bb = Real.exp (-(σ * bb) ^ 2) :=
      div_mul_cancel₀ _ hb.ne'
    have hEb0 : 0 ≤ Real.exp (-(σ * bb) ^ 2) / bb := div_nonneg (Real.exp_pos _).le hb.le
    have h2 := mul_nonneg hEb0 (sub_nonneg.mpr bb_ge)
    have hk := kk_hi
    have hσT : 0 ≤ σ * tailI (σ * bb) := mul_nonneg hσ hT0
    have h3 : (0.3678794412 : ℝ) ^ 12 ≤ 6145 / 1000000000 := by norm_num
    have h4 : σ * tailI (σ * bb) ≤ 6145 / 1000000000 / (7071 / 10000) := by
      have h6 : Real.exp (-(σ * bb) ^ 2) / bb * (7071 / 10000) ≤ 6145 / 1000000000 := by
        nlinarith
      rw [le_div_iff₀ (by norm_num)]; nlinarith
    calc σ / 2 * (kk * tailI (σ * bb)) = kk / 2 * (σ * tailI (σ * bb)) := by ring
      _ ≤ (11283791681 / 10000000000) / 2 * (6145 / 1000000000 / (7071 / 10000)) :=
          mul_le_mul (by linarith) h4 hσT (by norm_num)
      _ ≤ 1 / 100000 := by norm_num
  have hE0 := Real.exp_pos (-(Real.log 2 * ev qq (σ * aa)))
  have hkT0 : 0 ≤ σ / 2 * (kk * tailI (σ * bb)) :=
    mul_nonneg (by linarith) (mul_nonneg kk_pos.le hT0)
  have hE0' : 0 ≤ σ / 2 * Real.exp (-(Real.log 2 * ev qq (σ * aa))) :=
    mul_nonneg (by linarith) hE0.le
  unfold x5r
  rw [show 1 - Real.exp (-(Real.log 2 * ev qq (σ * aa))) - (1 - kk * tailI (σ * bb)) =
      kk * tailI (σ * bb) - Real.exp (-(Real.log 2 * ev qq (σ * aa))) by ring]
  rcases abs_cases (kk * tailI (σ * bb) - Real.exp (-(Real.log 2 * ev qq (σ * aa)))) with
    ⟨h, _⟩ | ⟨h, _⟩
  · rw [h]; nlinarith
  · rw [h]; nlinarith

theorem medium_case (σ : ℝ) (hσ : 0 ≤ σ) (hu1 : 1 ≤ σ * aa) (hu2 : σ * aa ≤ 7 / 2) :
    σ / 2 * |x5r (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤ 1 / 100000 := by
  have hH := H_bound (σ * aa) hu1 hu2
  have hU := H_U
  have hHu : |x5r (σ * aa) - VoltaChallenge.erf (σ * aa)| ≤
      2 / 1000000 + 25 / 10000000 * (7 / 2 - σ * aa) := by
    rw [abs_le] at hH hU ⊢; constructor <;> linarith [hH.1, hH.2, hU.1, hU.2]
  have hab : σ * aa ≤ σ * bb := mul_le_mul_of_nonneg_left aa_le_bb hσ
  obtain ⟨hm1, hm2⟩ := gI_mono _ _ hab
  have hk0 := kk_pos
  have hk := kk_hi
  have hErf1 : 0 ≤ VoltaChallenge.erf (σ * bb) - VoltaChallenge.erf (σ * aa) := by
    rw [erf_eq, erf_eq, ← mul_sub]; exact mul_nonneg hk0.le hm1
  have hErf2 : VoltaChallenge.erf (σ * bb) - VoltaChallenge.erf (σ * aa) ≤
      kk * (σ * bb - σ * aa) := by
    rw [erf_eq, erf_eq, ← mul_sub]; exact mul_le_mul_of_nonneg_left hm2 hk0.le
  have hσb : σ ≤ 5 := by
    have := mul_le_mul_of_nonneg_left aa_ge hσ
    nlinarith
  have hmis : kk * (σ * bb - σ * aa) ≤ 1 / 10000000 := by
    have e : σ * bb - σ * aa = σ * (bb - aa) := by ring
    rw [e]
    have hba := bb_sub_aa
    have hba0 : 0 ≤ bb - aa := by linarith [aa_le_bb]
    calc kk * (σ * (bb - aa)) ≤ (11283791681 / 10000000000) * (5 * (13 / 1000000000)) :=
          mul_le_mul hk (mul_le_mul hσb hba hba0 (by norm_num)) (mul_nonneg hσ hba0) (by norm_num)
      _ ≤ 1 / 10000000 := by norm_num
  have hTot : |x5r (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤
      2 / 1000000 + 25 / 10000000 * (7 / 2 - σ * aa) + 1 / 10000000 := by
    rw [abs_le] at hHu ⊢; constructor <;> linarith [hHu.1, hHu.2]
  calc σ / 2 * |x5r (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤
        σ / 2 * (2 / 1000000 + 25 / 10000000 * (7 / 2 - σ * aa) + 1 / 10000000) :=
        mul_le_mul_of_nonneg_left hTot (by linarith)
    _ ≤ 1 / 100000 := by unfold aa; nlinarith [sq_nonneg (σ - 307 / 100)]

theorem core_small_pos (σ : ℝ) (hσ : 0 ≤ σ) (hu : σ * aa < (1.0029599666595458984375 : ℝ)) :
    σ / 2 * |ev Pq (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤ 1 / 100000 := by
  have ha := aa_pos
  have hc : (1.0029599666595458984375 : ℝ) < 10029600 / 10000000 := by norm_num
  have hu0 : 0 ≤ σ * aa := mul_nonneg hσ ha.le
  have hG := G_bound (σ * aa) hu0 (by linarith)
  have hab : σ * aa ≤ σ * bb := mul_le_mul_of_nonneg_left aa_le_bb hσ
  obtain ⟨hm1, hm2⟩ := gI_mono _ _ hab
  have hk0 := kk_pos
  have hk := kk_hi
  have hErf1 : 0 ≤ VoltaChallenge.erf (σ * bb) - VoltaChallenge.erf (σ * aa) := by
    rw [erf_eq, erf_eq, ← mul_sub]; exact mul_nonneg hk0.le hm1
  have hErf2 : VoltaChallenge.erf (σ * bb) - VoltaChallenge.erf (σ * aa) ≤
      kk * (σ * bb - σ * aa) := by
    rw [erf_eq, erf_eq, ← mul_sub]; exact mul_le_mul_of_nonneg_left hm2 hk0.le
  have hσb : σ ≤ 14185 / 10000 := by
    have := mul_le_mul_of_nonneg_left aa_ge hσ
    nlinarith
  have hmis : kk * (σ * bb - σ * aa) ≤ 3 / 100000000 := by
    have e : σ * bb - σ * aa = σ * (bb - aa) := by ring
    rw [e]
    have hba := bb_sub_aa
    have hba0 : 0 ≤ bb - aa := by linarith [aa_le_bb]
    calc kk * (σ * (bb - aa)) ≤
          (11283791681 / 10000000000) * (14185 / 10000 * (13 / 1000000000)) :=
          mul_le_mul hk (mul_le_mul hσb hba hba0 (by norm_num)) (mul_nonneg hσ hba0) (by norm_num)
      _ ≤ 3 / 100000000 := by norm_num
  have hTot : |ev Pq (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤
      13 / 1000000 * (σ * aa) + 3 / 100000000 := by
    rw [abs_le] at hG ⊢; constructor <;> linarith [hG.1, hG.2]
  calc σ / 2 * |ev Pq (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤
        σ / 2 * (13 / 1000000 * (σ * aa) + 3 / 100000000) :=
        mul_le_mul_of_nonneg_left hTot (by linarith)
    _ ≤ 1 / 100000 := by
        have h1 := mul_le_mul hσb hσb hσ (by norm_num)
        unfold aa; nlinarith

theorem core_large_pos (σ : ℝ) (hσ : 0 ≤ σ) (hu : (1.0029599666595458984375 : ℝ) ≤ σ * aa) :
    σ / 2 * |x5r (σ * aa) - VoltaChallenge.erf (σ * bb)| ≤ 1 / 100000 := by
  by_cases h : σ * aa ≤ 7 / 2
  · have hc : (1 : ℝ) ≤ 1.0029599666595458984375 := by norm_num
    exact medium_case σ hσ (by linarith) h
  · exact tail_case σ hσ (not_le.mp h)

/-! ## Challenge-shaped wrappers -/

noncomputable def smallP (x : ℝ) : ℝ :=
  x * (1 + (8615379 / 2 ^ 26 : ℝ) + x * x * ((-3155179 / 2 ^ 23 : ℝ) + x * x *
    ((15145135 / 2 ^ 27 : ℝ) + x * x * ((-14425063 / 2 ^ 29 : ℝ) + x * x *
    ((5597941 / 2 ^ 30 : ℝ) + x * x * ((-440937 / 2 ^ 29 : ℝ) + x * x *
    (5829813 / 2 ^ 36 : ℝ)))))))

theorem smallP_eq (x : ℝ) : smallP x = ev Pq x := by
  simp only [smallP, ev, Pq]; push_cast; ring

theorem smallP_neg (x : ℝ) : smallP (-x) = -smallP x := by unfold smallP; ring

noncomputable def x5fun (x : ℝ) : ℝ :=
  1 - Real.exp (-x * (1 + (5270561 / 2 ^ 23 : ℝ) + x * ((7686591 / 2 ^ 23 : ℝ) + x *
    ((5143683 / 2 ^ 25 : ℝ) + x * ((-4604081 / 2 ^ 27 : ℝ) + x * ((11305995 / 2 ^ 31 : ℝ) +
    x * ((-16081081 / 2 ^ 35 : ℝ) + x * (2257551 / 2 ^ 37 : ℝ))))))) * Real.log 2)

theorem x5fun_eq (x : ℝ) : x5fun x = x5r x := by
  unfold x5fun x5r
  congr 2
  simp only [ev, qq, pl]; push_cast; ring

theorem rev_tri (x e : ℝ) (he : 0 ≤ e) : |(|x| - e)| ≤ |x - e| := by
  rcases le_or_gt 0 x with h | h
  · rw [abs_of_nonneg h]
  · rw [abs_of_neg h, abs_of_neg (by linarith : x - e < 0), abs_le]
    constructor <;> linarith

theorem core_small (v : ℝ) (hv : |v * (11863283 / 2 ^ 24 : ℝ)| < (1.0029599666595458984375 : ℝ)) :
    |v| / 2 * |smallP (v * (11863283 / 2 ^ 24 : ℝ)) -
      VoltaChallenge.erf (v * (6369051672525773 / 2 ^ 53 : ℝ))| ≤ (0.00001 : ℝ) := by
  have ea : (11863283 / 2 ^ 24 : ℝ) = aa := rfl
  have eb : (6369051672525773 / 2 ^ 53 : ℝ) = bb := rfl
  have e5 : (0.00001 : ℝ) = 1 / 100000 := by norm_num
  rw [ea] at hv; rw [ea, eb, e5]
  rcases le_or_gt 0 v with h | h
  · rw [abs_of_nonneg (mul_nonneg h aa_pos.le)] at hv
    rw [abs_of_nonneg h, smallP_eq]
    exact core_small_pos v h hv
  · rw [abs_of_neg (mul_neg_of_neg_of_pos h aa_pos)] at hv
    rw [abs_of_neg h, show v * aa = -((-v) * aa) by ring, show v * bb = -((-v) * bb) by ring,
      smallP_neg, erf_neg, smallP_eq,
      show -ev Pq (-v * aa) - -VoltaChallenge.erf (-v * bb) =
        -(ev Pq (-v * aa) - VoltaChallenge.erf (-v * bb)) by ring, abs_neg]
    exact core_small_pos (-v) (by linarith) (by linarith)

theorem core_large (v : ℝ)
    (hv : (1.0029599666595458984375 : ℝ) ≤ |v * (11863283 / 2 ^ 24 : ℝ)|) :
    |v| / 2 * |(if v * (11863283 / 2 ^ 24 : ℝ) < (0 : ℝ)
        then -|x5fun (|v * (11863283 / 2 ^ 24 : ℝ)|)|
        else x5fun (|v * (11863283 / 2 ^ 24 : ℝ)|)) -
      VoltaChallenge.erf (v * (6369051672525773 / 2 ^ 53 : ℝ))| ≤ (0.00001 : ℝ) := by
  have ea : (11863283 / 2 ^ 24 : ℝ) = aa := rfl
  have eb : (6369051672525773 / 2 ^ 53 : ℝ) = bb := rfl
  have e5 : (0.00001 : ℝ) = 1 / 100000 := by norm_num
  rw [ea] at hv; rw [ea, eb, e5]
  rcases le_or_gt 0 v with h | h
  · have hva : 0 ≤ v * aa := mul_nonneg h aa_pos.le
    rw [abs_of_nonneg hva] at hv ⊢
    rw [if_neg (not_lt.mpr hva), abs_of_nonneg h, x5fun_eq]
    exact core_large_pos v h hv
  · have hva : v * aa < 0 := mul_neg_of_neg_of_pos h aa_pos
    rw [abs_of_neg hva] at hv ⊢
    rw [if_pos hva, abs_of_neg h, x5fun_eq, show v * bb = -((-v) * bb) by ring, erf_neg,
      show -(v * aa) = (-v) * aa by ring]
    rw [show -(v * aa) = (-v) * aa by ring] at hv
    have hb0 : 0 ≤ VoltaChallenge.erf ((-v) * bb) :=
      erf_nonneg _ (mul_nonneg (by linarith) bb_pos.le)
    calc -v / 2 * |(-|x5r (-v * aa)|) - -VoltaChallenge.erf (-v * bb)| =
        -v / 2 * |(|x5r (-v * aa)| - VoltaChallenge.erf (-v * bb))| := by
          rw [show (-|x5r (-v * aa)|) - -VoltaChallenge.erf (-v * bb) =
            -(|x5r (-v * aa)| - VoltaChallenge.erf (-v * bb)) by ring, abs_neg]
      _ ≤ -v / 2 * |x5r (-v * aa) - VoltaChallenge.erf (-v * bb)| :=
          mul_le_mul_of_nonneg_left (rev_tri _ _ hb0) (by linarith)
      _ ≤ 1 / 100000 := core_large_pos (-v) (by linarith) hv

theorem horner7 (c6 c5 c4 c3 c2 c1 c0 x2 x3 : ℝ) :
    ((((((((((((((c6 * x2) + c5) * x2) + c4) * x2) + c3) * x2) + c2) * x2) + c1) * x2) + c0) *
      x3) + x3)
      = x3 * (1 + c0 + x2 * (c1 + x2 * (c2 + x2 * (c3 + x2 * (c4 + x2 * (c5 + x2 * c6)))))) := by
  ring

theorem reshape (v A E : ℝ) :
    |v * (0.5 : ℝ) * (A + 1) - (0.5 : ℝ) * v * (1 + E)| = |v| / 2 * |A - E| := by
  have h05 : (0.5 : ℝ) = 1 / 2 := by norm_num
  have h : v * (0.5 : ℝ) * (A + 1) - (0.5 : ℝ) * v * (1 + E) = (v / 2) * (A - E) := by
    rw [h05]; ring
  rw [h, abs_mul, abs_div]
  norm_num

theorem y_0 : VoltaChallenge.y_0 := by
  intro v0
  dsimp only
  rw [reshape]
  by_cases hs : (1.0029599666595458984375 : ℝ) ≤ |v0 * (11863283 / 2 ^ 24 : ℝ)|
  · have hn : ¬ (|v0 * (11863283 / 2 ^ 24 : ℝ)| < (1.0029599666595458984375 : ℝ)) :=
      not_lt.mpr hs
    simp only [ge_iff_le, hs, hn, ↓reduceIte]
    rw [horner7]
    exact core_large v0 hs
  · have hn : |v0 * (11863283 / 2 ^ 24 : ℝ)| < (1.0029599666595458984375 : ℝ) := not_le.mp hs
    simp only [ge_iff_le, hs, hn, ↓reduceIte]
    rw [horner7]
    exact core_small v0 hn

end VoltaProofs
