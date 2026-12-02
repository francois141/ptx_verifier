import challenge

set_option maxRecDepth 16384
set_option maxHeartbeats 0

namespace VoltaProofs

lemma Lbound (t : ℝ) (ht : 0 ≤ t) : 2 * t ^ 2 * Real.exp (-t) ≤ (1 + Real.exp (-t)) ^ 2 := by
  have hs : 0 ≤ t / 4 := by linarith
  have hWw : Real.exp (t/4) * Real.exp (-(t/4)) = 1 := by
    rw [← Real.exp_add]; simp
  have hsinh : 2 * (t/4) ≤ Real.exp (t/4) - Real.exp (-(t/4)) := by
    have := (Real.self_le_sinh_iff).2 hs
    rw [Real.sinh_eq] at this
    linarith
  have hr : Real.exp (-t) = Real.exp (-(t/4)) ^ 4 := by
    rw [← Real.exp_nat_mul]; congr 1; push_cast; ring
  rw [hr]
  have hw : 0 < Real.exp (-(t/4)) := Real.exp_pos _
  have hW : 0 < Real.exp (t/4) := Real.exp_pos _
  generalize Real.exp (-(t/4)) = w at *
  generalize Real.exp (t/4) = W at *
  have h1 : 2 * (t/4) * w ≤ 1 - w ^ 2 := by
    nlinarith [mul_le_mul_of_nonneg_right hsinh hw.le]
  have h0 : 0 ≤ 2 * (t/4) * w := mul_nonneg (by linarith) hw.le
  have h3 : (2 * (t/4) * w) ^ 2 ≤ (1 - w ^ 2) ^ 2 := pow_le_pow_left₀ h0 h1 2
  have h4 : w ^ 2 * (t^2/4 + 2) ≤ 1 + w ^ 4 := by nlinarith
  have h5 : (w ^ 2 * (t^2/4 + 2)) ^ 2 ≤ (1 + w ^ 4) ^ 2 :=
    pow_le_pow_left₀ (by positivity) h4 2
  nlinarith [mul_nonneg (pow_nonneg hw.le 4) (sq_nonneg (t^2/4 - 2))]

lemma Gbound (k y : ℝ) (hk0 : 1 - 1.4e-8 ≤ k) (hk1 : k ≤ 1) (hy : 0 ≤ y) :
    |y / (1 + Real.exp (-(k*y))) - y / (1 + Real.exp (-y))| ≤ (0.000000008 : ℝ) := by
  have hq := Real.exp_pos (-(k*y))
  have hp := Real.exp_pos (-y)
  have hf := Real.exp_pos (-((1-k)*y))
  have hpq : Real.exp (-y) = Real.exp (-(k*y)) * Real.exp (-((1-k)*y)) := by
    rw [← Real.exp_add]; congr 1; ring
  have hεy : 0 ≤ (1-k)*y := mul_nonneg (by linarith) hy
  have hf1 : Real.exp (-((1-k)*y)) ≤ 1 := Real.exp_le_one_iff.2 (by linarith)
  have hf0 : 1 - (1-k)*y ≤ Real.exp (-((1-k)*y)) := by
    have := Real.add_one_le_exp (-((1-k)*y)); linarith
  have hL := Lbound (k*y) (mul_nonneg (by linarith) hy)
  have hQlb := Real.add_one_le_exp (k*y/3)
  have hQpos := Real.exp_pos (k*y/3)
  have h3 : Real.exp (k*y) = Real.exp (k*y/3) ^ 3 := by
    rw [← Real.exp_nat_mul]; congr 1; push_cast; ring
  have hQ : Real.exp (-(k*y)) * Real.exp (k*y/3) ^ 3 = 1 := by
    rw [← h3, ← Real.exp_add]; simp
  generalize Real.exp (-(k*y)) = q at *
  generalize Real.exp (-y) = p at *
  generalize Real.exp (-((1-k)*y)) = f at *
  generalize Real.exp (k*y/3) = Q at *
  have h1q : (1 + q) ≠ 0 := by linarith
  have h1p : (1 + p) ≠ 0 := by linarith
  have hden : 0 < (1+p)*(1+q) := mul_pos (by linarith) (by linarith)
  have hD : y / (1 + q) - y / (1 + p) = -(y*(q-p)) / ((1+p)*(1+q)) := by
    rw [div_sub_div _ _ h1q h1p]; ring
  have hnum : 0 ≤ y*(q-p) := by
    apply mul_nonneg hy; rw [hpq]; nlinarith [mul_le_mul_of_nonneg_left hf1 hq.le]
  have key : y*(q-p) ≤ 0.000000008 * ((1+p)*(1+q)) := by
    by_cases hyb : y ≤ 100000
    · have hZ : 0 ≤ y^2 * q := mul_nonneg (sq_nonneg y) hq.le
      have ha : y*(q-p) ≤ (1-k)*(y^2*q) := by
        rw [hpq]
        have := mul_le_mul_of_nonneg_left (show 1 - f ≤ (1-k)*y by linarith) (mul_nonneg hy hq.le)
        nlinarith
      have hb : 2*k^2*(y^2*q) ≤ (1+q)^2 := by
        have : 2*k^2*(y^2*q) = 2*(k*y)^2*q := by ring
        rw [this]; exact hL
      have hc : (1 - (1-k)*y)*(1+q) ≤ 1 + p := by
        rw [hpq]; nlinarith [mul_le_mul_of_nonneg_left hf0 hq.le]
      have hA : 0.998 ≤ 1 - (1-k)*y := by
        have := mul_le_mul (show 1 - k ≤ 1.4e-8 by linarith) hyb hy (by norm_num)
        norm_num at this
        linarith
      have hd : (1 - (1-k)*y)*(1+q)^2 ≤ (1+p)*(1+q) := by
        have := mul_le_mul_of_nonneg_right hc (show (0:ℝ) ≤ 1 + q by linarith)
        nlinarith
      have hk2 : 0.99 ≤ k^2 := by nlinarith
      have hconst : (1-k) ≤ 0.000000008 * (1 - (1-k)*y) * 2 * k^2 := by
        have := mul_le_mul hA hk2 (by norm_num) (by linarith)
        nlinarith
      have e1 := mul_le_mul_of_nonneg_right hconst hZ
      have e2 := mul_le_mul_of_nonneg_left hb
        (show (0:ℝ) ≤ 0.000000008 * (1 - (1-k)*y) by linarith)
      have e3 := mul_le_mul_of_nonneg_left hd (show (0:ℝ) ≤ 0.000000008 by norm_num)
      linarith
    · push_neg at hyb
      have hQ1 : 33000 ≤ Q := by
        nlinarith [mul_nonneg (show 0 ≤ k - 0.99 by linarith) hy]
      have hQ2 : y/4 ≤ Q := by
        nlinarith [mul_nonneg (show 0 ≤ k - 3/4 by linarith) hy]
      have hQ3 : 33000*33000*(y/4) ≤ Q*Q*Q :=
        mul_le_mul (mul_le_mul hQ1 hQ1 (by norm_num) (by linarith)) hQ2 (by linarith)
          (mul_nonneg hQpos.le hQpos.le)
      have hyq : y*q ≤ 0.000000008 := by
        have hq' : q = 1 / Q^3 := by
          rw [eq_div_iff (ne_of_gt (pow_pos hQpos 3))]; exact hQ
        rw [hq', mul_one_div, div_le_iff₀ (pow_pos hQpos 3)]
        nlinarith [hQ3]
      nlinarith [mul_nonneg hy hp.le, mul_pos hp hq, hyq]
  rw [hD, neg_div, abs_neg, abs_of_nonneg (div_nonneg hnum hden.le), div_le_iff₀ hden]
  exact key

lemma Dsymm (k x : ℝ) :
    x / (1 + Real.exp (-(k*x))) - x / (1 + Real.exp (-x)) =
    (-x) / (1 + Real.exp (-(k*(-x)))) - (-x) / (1 + Real.exp (-(-x))) := by
  have hA := Real.exp_pos (-(k*x))
  have hB := Real.exp_pos (-x)
  rw [show -(k*(-x)) = -(-(k*x)) by ring, Real.exp_neg (-(k*x)), Real.exp_neg (-x)]
  generalize Real.exp (-(k*x)) = A at *
  generalize Real.exp (-x) = B at *
  have h1 : (1 + A) ≠ 0 := by linarith
  have h2 : (1 + B) ≠ 0 := by linarith
  have h1' : (A + 1) ≠ 0 := by linarith
  have h2' : (B + 1) ≠ 0 := by linarith
  have h3 : A ≠ 0 := ne_of_gt hA
  have h4 : B ≠ 0 := ne_of_gt hB
  field_simp <;> ring

theorem key (x0 x2 : ℝ) (h : x0 = x2) :
    let x1 := Real.exp (((-12102203 / 2 ^ 23 : ℝ) * (if (87.3365478515625 : ℝ) < x0 then (-64 : ℝ) + x0 else x0)) * Real.log (2 : ℝ))
    |(((1 : ℝ) / ((1 : ℝ) + (if (87.3365478515625 : ℝ) < x0 then (3330985 / 2 ^ 114 : ℝ) * x1 else x1))) * x0) - (x2 / ((1 : ℝ) + Real.exp (-x2)))| ≤ (0.000000008 : ℝ) := by
  dsimp only
  rw [← h]
  obtain ⟨k, hk⟩ : ∃ k : ℝ, k = 12102203 / 2^23 * Real.log 2 := ⟨_, rfl⟩
  have hk0 : 1 - 1.4e-8 ≤ k := by
    rw [hk]; have := Real.log_two_gt_d9; norm_num at this ⊢; linarith
  have hk1 : k ≤ 1 := by
    rw [hk]; have := Real.log_two_lt_d9; norm_num at this ⊢; linarith
  split_ifs with hx
  · have e2 : (-12102203 / 2 ^ 23 : ℝ) * (-64 + x0) * Real.log 2 = -(k*(x0-64)) := by
      rw [hk]; ring
    rw [e2]
    have hR := Real.add_one_le_exp (k*(x0-64))
    have hRpos := Real.exp_pos (k*(x0-64))
    have hapos := Real.exp_pos (-(k*(x0-64)))
    have hRa : Real.exp (-(k*(x0-64))) * Real.exp (k*(x0-64)) = 1 := by
      rw [← Real.exp_add]; simp
    have hP := Real.add_one_le_exp (x0/16)
    have hPpos := Real.exp_pos (x0/16)
    have hp := Real.exp_pos (-x0)
    have hP16 : Real.exp x0 = Real.exp (x0/16) ^ 16 := by
      rw [← Real.exp_nat_mul]; congr 1; push_cast; ring
    have hpP : Real.exp (-x0) * Real.exp (x0/16) ^ 16 = 1 := by
      rw [← hP16, ← Real.exp_add]; simp
    have hK : (3330985 / 2 ^ 114 : ℝ) ≤ 1e-27 := by norm_num
    have hK0 : (0:ℝ) < 3330985 / 2 ^ 114 := by norm_num
    have hxm : (87.3 : ℝ) < x0 := by norm_num at hx ⊢; linarith
    generalize (3330985 / 2 ^ 114 : ℝ) = K at *
    generalize Real.exp (-(k*(x0-64))) = a0 at *
    generalize Real.exp (k*(x0-64)) = R at *
    generalize Real.exp (-x0) = p at *
    generalize Real.exp (x0/16) = P at *
    have hxa : x0 * (K * a0) ≤ 1e-9 := by
      have hR4 : x0/4 ≤ R := by
        nlinarith [mul_nonneg (show 0 ≤ k - 0.99 by linarith) (show 0 ≤ x0 - 64 by linarith)]
      have ha0 : a0 = 1 / R := by rw [eq_div_iff (ne_of_gt hRpos)]; exact hRa
      rw [ha0, show x0 * (K * (1/R)) = (K*x0)/R by ring, div_le_iff₀ hRpos]
      nlinarith [mul_le_mul_of_nonneg_right hK hRpos.le, mul_le_mul_of_nonneg_left hR4 hK0.le]
    have hxp : x0 * p ≤ 1e-9 := by
      have hP6 : (6.4:ℝ) ≤ P := by linarith
      have hP15 : (6.4:ℝ)^15 ≤ P^15 := pow_le_pow_left₀ (by norm_num) hP6 15
      have hm : (x0/16) * 6.4^15 ≤ P * P^15 :=
        mul_le_mul (by linarith) hP15 (by norm_num) (by linarith)
      have hp' : p = 1 / P^16 := by
        rw [eq_div_iff (ne_of_gt (pow_pos hPpos 16))]; exact hpP
      rw [hp', mul_one_div, div_le_iff₀ (pow_pos hPpos 16)]
      have h16 : P^16 = P * P^15 := by ring
      rw [h16]
      norm_num at hm
      linarith
    have ha : 0 ≤ K * a0 := mul_nonneg hK0.le hapos.le
    generalize K * a0 = a at *
    have h1a : (1 + a) ≠ 0 := by linarith
    have h1p : (1 + p) ≠ 0 := by linarith
    have hD : 1 / (1 + a) * x0 - x0 / (1 + p) = x0*p/(1+p) - x0*a/(1+a) := by
      field_simp <;> ring
    rw [hD]
    have hx0 : 0 ≤ x0 := by linarith
    have t1 : x0*p/(1+p) ≤ x0*p := div_le_self (mul_nonneg hx0 hp.le) (by linarith)
    have t2 : x0*a/(1+a) ≤ x0*a := div_le_self (mul_nonneg hx0 ha) (by linarith)
    have t3 : 0 ≤ x0*p/(1+p) := div_nonneg (mul_nonneg hx0 hp.le) (by linarith)
    have t4 : 0 ≤ x0*a/(1+a) := div_nonneg (mul_nonneg hx0 ha) (by linarith)
    rw [abs_le]; constructor <;> linarith
  · have e1 : (-12102203 / 2 ^ 23 : ℝ) * x0 * Real.log 2 = -(k*x0) := by rw [hk]; ring
    rw [e1, show 1 / (1 + Real.exp (-(k*x0))) * x0 = x0 / (1 + Real.exp (-(k*x0))) by ring]
    by_cases hx0 : 0 ≤ x0
    · exact Gbound k x0 hk0 hk1 hx0
    · rw [Dsymm k x0]; exact Gbound k (-x0) hk0 hk1 (by linarith)

theorem c_0 : VoltaChallenge.c_0 := by
  unfold VoltaChallenge.c_0
  intro v0 v1 v2 v3 v4 v5 v6 v7 v8 v9 v10 v11 v12 v13 v14 v15
    v16 v17 v18 v19 v20 v21 v22 v23 v24 v25 v26 v27 v28 v29 v30 v31
    v32 v33 v34 v35 v36 v37 v38 v39 v40 v41 v42 v43 v44 v45 v46 v47
    v48 v49 v50 v51 v52 v53 v54 v55 v56 v57 v58 v59 v60 v61 v62 v63
    v64 v65 v66 v67 v68 v69 v70 v71 v72 v73 v74 v75 v76 v77 v78 v79
    v80 v81 v82 v83 v84 v85 v86 v87 v88 v89 v90 v91 v92 v93 v94 v95
    v96 v97 v98 v99 v100 v101 v102 v103 v104 v105 v106 v107 v108 v109 v110 v111
    v112 v113 v114 v115 v116 v117 v118 v119 v120 v121 v122 v123 v124 v125 v126 v127
    v128 v129 v130 v131 v132 v133 v134 v135 v136 v137 v138 v139 v140 v141 v142 v143
    v144 v145 v146 v147 v148 v149 v150 v151 v152 v153 v154 v155 v156 v157 v158 v159
    v160 v161 v162 v163 v164 v165 v166 v167 v168 v169 v170 v171 v172 v173 v174 v175
    v176 v177 v178 v179 v180 v181 v182 v183 v184 v185 v186 v187 v188 v189 v190 v191
    v192 v193 v194 v195 v196 v197 v198 v199 v200 v201 v202 v203 v204 v205 v206 v207
    v208 v209 v210 v211 v212 v213 v214 v215 v216 v217 v218 v219 v220 v221 v222 v223
    v224 v225 v226 v227 v228 v229 v230 v231 v232 v233 v234 v235 v236 v237 v238 v239
    v240 v241 v242 v243 v244 v245 v246 v247 v248 v249 v250 v251 v252 v253 v254 v255
    v256 v257 v258 v259 v260 v261 v262 v263 v264 v265 v266 v267 v268 v269 v270 v271
    v272 v273 v274 v275 v276 v277 v278 v279 v280 v281 v282 v283 v284 v285 v286 v287
    v288 v289 v290 v291 v292 v293 v294 v295 v296 v297 v298 v299 v300 v301 v302 v303
    v304 v305 v306 v307 v308 v309 v310 v311 v312 v313 v314 v315 v316 v317 v318 v319
    v320 v321 v322 v323 v324 v325 v326 v327 v328 v329 v330 v331 v332 v333 v334 v335
    v336 v337 v338 v339 v340 v341 v342 v343 v344 v345 v346 v347 v348 v349 v350 v351
    v352 v353 v354 v355 v356 v357 v358 v359 v360 v361 v362 v363 v364 v365 v366 v367
    v368 v369 v370 v371 v372 v373 v374 v375 v376 v377 v378 v379 v380 v381 v382 v383
    v384 v385 v386 v387 v388 v389 v390 v391 v392 v393 v394 v395 v396 v397 v398 v399
    v400 v401 v402 v403 v404 v405 v406 v407 v408 v409 v410 v411 v412 v413 v414 v415
    v416 v417 v418 v419 v420 v421 v422 v423 v424 v425 v426 v427 v428 v429 v430 v431
    v432 v433 v434 v435 v436 v437 v438 v439 v440 v441 v442 v443 v444 v445 v446 v447
    v448 v449 v450 v451 v452 v453 v454 v455 v456 v457 v458 v459 v460 v461 v462 v463
    v464 v465 v466 v467 v468 v469 v470 v471 v472 v473 v474 v475 v476 v477 v478 v479
    v480 v481 v482 v483 v484 v485 v486 v487 v488 v489 v490 v491 v492 v493 v494 v495
    v496 v497 v498 v499 v500 v501 v502 v503 v504 v505 v506 v507 v508 v509 v510 v511
  exact key _ _ (by ring)

end VoltaProofs
