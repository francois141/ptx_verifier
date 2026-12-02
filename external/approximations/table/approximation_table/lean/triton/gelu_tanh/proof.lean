import challenge

set_option maxRecDepth 16384
set_option maxHeartbeats 4000000

namespace VoltaProofs

noncomputable def aF (s : ℝ) : ℝ := ((s * (s * (s * (12003091 / 2 ^ 28 : ℝ)))) + s) * (6693141 / 2 ^ 23 : ℝ)
noncomputable def bF (s : ℝ) : ℝ := (7186705221432913 / 2 ^ 53 : ℝ) * (s + ((((6444110634811895 / 2 ^ 57 : ℝ) * s) * s) * s))

noncomputable def G (s a b : ℝ) : ℝ :=
  s * (Real.exp (a * 2) - Real.exp (2 * b)) / ((Real.exp (a * 2) + 1) * (Real.exp (2 * b) + 1))

lemma alg (s A B : ℝ) (hA : 0 < A) (hB : 0 < B) :
    (s * (0.5 : ℝ)) * (((A - (1 : ℝ)) / (A + (1 : ℝ))) + (1 : ℝ)) - (((0.5 : ℝ) * s) * ((1 : ℝ) + ((B - (1 : ℝ)) / (B + (1 : ℝ)))))
      = s * (A - B) / ((A + 1) * (B + 1)) := by
  have h5 : (0.5 : ℝ) = 1 / 2 := by norm_num
  rw [h5]
  have hA1 : A + 1 ≠ 0 := by linarith
  have hB1 : B + 1 ≠ 0 := by linarith
  field_simp
  ring

lemma Gsym (s a b : ℝ) : G s a b = G (-s) (-a) (-b) := by
  unfold G
  have e1 : Real.exp ((-a) * 2) = (Real.exp (a * 2))⁻¹ := by rw [← Real.exp_neg]; congr 1; ring
  have e2 : Real.exp (2 * (-b)) = (Real.exp (2 * b))⁻¹ := by rw [← Real.exp_neg]; congr 1; ring
  rw [e1, e2]
  have hA := Real.exp_pos (a * 2)
  have hB := Real.exp_pos (2 * b)
  field_simp
  ring

lemma bound0 (s : ℝ) (hs : 0 ≤ s) : |G s (aF s) (bF s)| ≤ (0.000000008 : ℝ) := by
  obtain ⟨α, hα⟩ : ∃ α : ℝ, α = (6693141 / 2 ^ 23 : ℝ) - 7186705221432913 / 2 ^ 53 := ⟨_, rfl⟩
  obtain ⟨β, hβ⟩ : ∃ β : ℝ, β = (6693141 / 2 ^ 23 : ℝ) * (12003091 / 2 ^ 28)
      - (7186705221432913 / 2 ^ 53) * (6444110634811895 / 2 ^ 57) := ⟨_, rfl⟩
  obtain ⟨Cb, hCb⟩ : ∃ c : ℝ, c = (7186705221432913 / 2 ^ 53 : ℝ) := ⟨_, rfl⟩
  obtain ⟨Db, hDb⟩ : ∃ c : ℝ, c = (7186705221432913 / 2 ^ 53 : ℝ) * (6444110634811895 / 2 ^ 57) := ⟨_, rfl⟩
  obtain ⟨Ca, hCa⟩ : ∃ c : ℝ, c = (6693141 / 2 ^ 23 : ℝ) := ⟨_, rfl⟩
  obtain ⟨Da, hDa⟩ : ∃ c : ℝ, c = (6693141 / 2 ^ 23 : ℝ) * (12003091 / 2 ^ 28) := ⟨_, rfl⟩
  have hd : aF s - bF s = α * s + β * s ^ 3 := by rw [hα, hβ]; unfold aF bF; ring
  have hbe : bF s = Cb * s + Db * s ^ 3 := by rw [hCb, hDb]; unfold bF; ring
  have hae : aF s = Ca * s + Da * s ^ 3 := by rw [hCa, hDa]; unfold aF; ring
  have hα0 : 0 < α := by rw [hα]; norm_num
  have hα1 : α ≤ 2.27e-8 := by rw [hα]; norm_num
  have hβ0 : β < 0 := by rw [hβ]; norm_num
  have hαβ1 : 0 < α + 100 * β := by rw [hα, hβ]; norm_num
  have hαβ2 : α + 121 * β < 0 := by rw [hα, hβ]; norm_num
  have hCb1 : 0.7978 ≤ Cb := by rw [hCb]; norm_num
  have hDb1 : 0.0356 ≤ Db := by rw [hDb]; norm_num
  have hCa1 : 0.79 ≤ Ca := by rw [hCa]; norm_num
  have hDa1 : 0.035 ≤ Da := by rw [hDa]; norm_num
  unfold G
  generalize aF s = a at hd hae ⊢
  generalize bF s = b at hd hbe ⊢
  have hs3 : 0 ≤ s ^ 3 := pow_nonneg hs 3
  have hL : 0.7978 * s + 0.0356 * s ^ 3 ≤ b := by
    rw [hbe]; nlinarith [mul_le_mul_of_nonneg_right hCb1 hs, mul_le_mul_of_nonneg_right hDb1 hs3]
  have hL0 : 0 ≤ 0.7978 * s + 0.0356 * s ^ 3 := by positivity
  have hb0 : 0 ≤ b := le_trans hL0 hL
  have hb2 : 0.7978 ^ 2 * s ^ 2 + 2 * 0.7978 * 0.0356 * s ^ 4 ≤ b ^ 2 := by
    have := mul_le_mul hL hL hL0 hb0
    nlinarith [pow_nonneg hs 6]
  have hb3 : (0.7978 * s) ^ 3 ≤ b ^ 3 := by
    have h1 : 0.7978 * s ≤ b := by nlinarith
    exact pow_le_pow_left₀ (by positivity) h1 3
  have hg : 2.4 * s ≤ 2 / 3 + 8 / 9 * (1 + b + b ^ 2 / 2 + b ^ 3 / 6) := by
    nlinarith [mul_nonneg hs (sq_nonneg (s - 3 / 2)), sq_nonneg (s ^ 2 - 9 / 4), sq_nonneg (s - 3 / 2)]
  have hyT : 1 + b + b ^ 2 / 2 + b ^ 3 / 6 ≤ Real.exp b := by
    have := Real.sum_le_exp_of_nonneg hb0 4
    norm_num [Finset.sum_range_succ, Nat.factorial] at this
    linarith
  have hBy : Real.exp (2 * b) = Real.exp b * Real.exp b := by rw [← Real.exp_add]; congr 1; ring
  have hy0 : 0 < Real.exp b := Real.exp_pos b
  generalize Real.exp b = y at hyT hBy hy0
  have hy2 : 2.4 * s * y ≤ y ^ 2 + 1 := by
    nlinarith [sq_nonneg (y - 3), mul_le_mul_of_nonneg_left (show 2.4 * s ≤ 2 / 3 + 8 / 9 * y by linarith) hy0.le]
  have hy4 : 5.76 * s ^ 2 * y ^ 2 ≤ (y ^ 2 + 1) ^ 2 := by
    have h0 : 0 ≤ 2.4 * s * y := by positivity
    have := mul_le_mul hy2 hy2 h0 (by positivity)
    nlinarith [this]
  rcases le_or_gt b a with hab | hab
  · -- case a ≥ b
    have hs11 : s ≤ 11 := by
      by_contra hcon
      push_neg at hcon
      have h3 : 121 * s ≤ s ^ 3 := by
        nlinarith [mul_le_mul_of_nonneg_left (show (121:ℝ) ≤ s ^ 2 by nlinarith) hs]
      nlinarith [mul_le_mul_of_nonpos_left h3 hβ0.le, mul_neg_of_neg_of_pos hαβ2 (by linarith : (0:ℝ) < s)]
    obtain ⟨x, hx⟩ : ∃ x : ℝ, x = a * 2 - 2 * b := ⟨_, rfl⟩
    have hβs : β * s ^ 3 ≤ 0 := by nlinarith
    have hx0 : 0 ≤ x := by rw [hx]; linarith
    have hx1 : x ≤ 2 * α * s := by rw [hx]; nlinarith
    have hαs : α * s ≤ 2.27e-8 * s := mul_le_mul_of_nonneg_right hα1 hs
    have hxs : x ≤ 5e-7 := by nlinarith
    have hex : Real.exp x - 1 - x ≤ x ^ 2 :=
      (abs_le.mp (Real.abs_exp_sub_one_sub_id_le (by rw [abs_le]; constructor <;> linarith))).2
    have hAeq : Real.exp (a * 2) = Real.exp (2 * b) * Real.exp x := by
      rw [← Real.exp_add, hx]; congr 1; ring
    have hE1 : 1 ≤ Real.exp x := Real.one_le_exp hx0
    rw [hAeq, hBy]
    generalize Real.exp x = E at hex hE1
    have hxx : x + x ^ 2 ≤ 4.6e-8 * s := by
      nlinarith [mul_le_mul_of_nonneg_left hxs hx0]
    have hD : 0 < (y * y * E + 1) * (y * y + 1) := by positivity
    have hnum : 0 ≤ s * (y * y * E - y * y) := by
      apply mul_nonneg hs
      nlinarith [mul_pos hy0 hy0]
    rw [abs_le]
    constructor
    · have := div_nonneg hnum hD.le
      linarith
    · rw [div_le_iff₀ hD]
      have hE2 : E - 1 ≤ 4.6e-8 * s := by linarith
      have hsy : 0 ≤ s * (y * y) := by positivity
      have h1 := mul_le_mul_of_nonneg_left hE2 hsy
      have hyy : 0 ≤ y * y := by positivity
      have h3 : (y * y + 1) ^ 2 ≤ (y * y * E + 1) * (y * y + 1) := by
        nlinarith [mul_nonneg (mul_nonneg (by linarith : (0:ℝ) ≤ y * y + 1) hyy) (by linarith : (0:ℝ) ≤ E - 1)]
      nlinarith [sq_nonneg (y ^ 2 + 1)]
  · -- case a < b
    have hs10 : 10 ≤ s := by
      by_contra hcon
      push_neg at hcon
      have h3 : s ^ 3 ≤ 100 * s := by
        nlinarith [mul_le_mul_of_nonneg_left (show s ^ 2 ≤ (100:ℝ) by nlinarith) hs]
      nlinarith [mul_le_mul_of_nonpos_left h3 hβ0.le, mul_nonneg hαβ1.le hs]
    have h3 : 100 * s ≤ s ^ 3 := by
      nlinarith [mul_le_mul_of_nonneg_left (show (100:ℝ) ≤ s ^ 2 by nlinarith) hs]
    have h7 : 7 * s ≤ a * 2 := by
      rw [hae]
      nlinarith [mul_le_mul_of_nonneg_right hCa1 hs, mul_le_mul_of_nonneg_right hDa1 hs3]
    have hA10 : (a * 2) ^ 10 / 3628800 ≤ Real.exp (a * 2) := by
      have := Real.pow_div_factorial_le_exp (a * 2) (by linarith) 10
      norm_num [Nat.factorial] at this
      linarith
    have hp : (7 * s) ^ 10 ≤ (a * 2) ^ 10 := pow_le_pow_left₀ (by positivity) h7 10
    have hs9 : (10:ℝ) ^ 9 ≤ s ^ 9 := pow_le_pow_left₀ (by norm_num) hs10 9
    have hs9' := mul_le_mul_of_nonneg_left hs9 hs
    have hA : s ≤ 8e-9 * Real.exp (a * 2) := by nlinarith
    have hlt : Real.exp (a * 2) < Real.exp (2 * b) := Real.exp_lt_exp.mpr (by linarith)
    have hApos := Real.exp_pos (a * 2)
    rw [hBy] at hlt ⊢
    generalize Real.exp (a * 2) = A at hA hlt hApos
    have hB0 : 0 < y * y := mul_pos hy0 hy0
    generalize y * y = B at hlt hB0 ⊢
    have hD : 0 < (A + 1) * (B + 1) := by positivity
    rw [abs_le]
    constructor
    · rw [le_div_iff₀ hD]
      nlinarith [mul_le_mul_of_nonneg_right hA hB0.le, mul_nonneg hs hApos.le, mul_pos hApos hB0]
    · rw [div_le_iff₀ hD]
      nlinarith [mul_nonneg hs (by linarith : (0:ℝ) ≤ B - A)]

lemma boundAll (s : ℝ) : |G s (aF s) (bF s)| ≤ (0.000000008 : ℝ) := by
  rcases le_or_gt 0 s with hs | hs
  · exact bound0 s hs
  · rw [Gsym s (aF s) (bF s), show -aF s = aF (-s) by unfold aF; ring,
      show -bF s = bF (-s) by unfold bF; ring]
    exact bound0 (-s) (by linarith)

lemma key (s t : ℝ) (h : s = t) :
    |((s * (0.5 : ℝ)) * (((Real.exp ((((s * (s * (s * (12003091 / 2 ^ 28 : ℝ)))) + s) * (6693141 / 2 ^ 23 : ℝ)) * (2 : ℝ)) - (1 : ℝ)) / (Real.exp ((((s * (s * (s * (12003091 / 2 ^ 28 : ℝ)))) + s) * (6693141 / 2 ^ 23 : ℝ)) * (2 : ℝ)) + (1 : ℝ))) + (1 : ℝ))) - (((0.5 : ℝ) * t) * ((1 : ℝ) + ((Real.exp ((2 : ℝ) * ((7186705221432913 / 2 ^ 53 : ℝ) * (t + ((((6444110634811895 / 2 ^ 57 : ℝ) * t) * t) * t)))) - (1 : ℝ)) / (Real.exp ((2 : ℝ) * ((7186705221432913 / 2 ^ 53 : ℝ) * (t + ((((6444110634811895 / 2 ^ 57 : ℝ) * t) * t) * t)))) + (1 : ℝ)))))| ≤ (0.000000008 : ℝ) := by
  subst h
  rw [alg _ _ _ (Real.exp_pos _) (Real.exp_pos _)]
  exact boundAll s

theorem c_0 : VoltaChallenge.c_0 := by
  intro v0 v1 v2 v3 v4 v5 v6 v7 v8 v9 v10 v11 v12 v13 v14 v15 v16 v17 v18 v19 v20 v21 v22 v23 v24 v25 v26 v27 v28 v29 v30 v31 v32 v33 v34 v35 v36 v37 v38 v39 v40 v41 v42 v43 v44 v45 v46 v47 v48 v49 v50 v51 v52 v53 v54 v55 v56 v57 v58 v59 v60 v61 v62 v63 v64 v65 v66 v67 v68 v69 v70 v71 v72 v73 v74 v75 v76 v77 v78 v79 v80 v81 v82 v83 v84 v85 v86 v87 v88 v89 v90 v91 v92 v93 v94 v95 v96 v97 v98 v99 v100 v101 v102 v103 v104 v105 v106 v107 v108 v109 v110 v111 v112 v113 v114 v115 v116 v117 v118 v119 v120 v121 v122 v123 v124 v125 v126 v127 v128 v129 v130 v131 v132 v133 v134 v135 v136 v137 v138 v139 v140 v141 v142 v143 v144 v145 v146 v147 v148 v149 v150 v151 v152 v153 v154 v155 v156 v157 v158 v159 v160 v161 v162 v163 v164 v165 v166 v167 v168 v169 v170 v171 v172 v173 v174 v175 v176 v177 v178 v179 v180 v181 v182 v183 v184 v185 v186 v187 v188 v189 v190 v191 v192 v193 v194 v195 v196 v197 v198 v199 v200 v201 v202 v203 v204 v205 v206 v207 v208 v209 v210 v211 v212 v213 v214 v215 v216 v217 v218 v219 v220 v221 v222 v223 v224 v225 v226 v227 v228 v229 v230 v231 v232 v233 v234 v235 v236 v237 v238 v239 v240 v241 v242 v243 v244 v245 v246 v247 v248 v249 v250 v251 v252 v253 v254 v255 v256 v257 v258 v259 v260 v261 v262 v263 v264 v265 v266 v267 v268 v269 v270 v271 v272 v273 v274 v275 v276 v277 v278 v279 v280 v281 v282 v283 v284 v285 v286 v287 v288 v289 v290 v291 v292 v293 v294 v295 v296 v297 v298 v299 v300 v301 v302 v303 v304 v305 v306 v307 v308 v309 v310 v311 v312 v313 v314 v315 v316 v317 v318 v319 v320 v321 v322 v323 v324 v325 v326 v327 v328 v329 v330 v331 v332 v333 v334 v335 v336 v337 v338 v339 v340 v341 v342 v343 v344 v345 v346 v347 v348 v349 v350 v351 v352 v353 v354 v355 v356 v357 v358 v359 v360 v361 v362 v363 v364 v365 v366 v367 v368 v369 v370 v371 v372 v373 v374 v375 v376 v377 v378 v379 v380 v381 v382 v383 v384 v385 v386 v387 v388 v389 v390 v391 v392 v393 v394 v395 v396 v397 v398 v399 v400 v401 v402 v403 v404 v405 v406 v407 v408 v409 v410 v411 v412 v413 v414 v415 v416 v417 v418 v419 v420 v421 v422 v423 v424 v425 v426 v427 v428 v429 v430 v431 v432 v433 v434 v435 v436 v437 v438 v439 v440 v441 v442 v443 v444 v445 v446 v447 v448 v449 v450 v451 v452 v453 v454 v455 v456 v457 v458 v459 v460 v461 v462 v463 v464 v465 v466 v467 v468 v469 v470 v471 v472 v473 v474 v475 v476 v477 v478 v479 v480 v481 v482 v483 v484 v485 v486 v487 v488 v489 v490 v491 v492 v493 v494 v495 v496 v497 v498 v499 v500 v501 v502 v503 v504 v505 v506 v507 v508 v509 v510 v511
  refine key _ _ ?_
  ring
theorem c_1 : VoltaChallenge.c_1 := by
  intro v0 v1 v2 v3 v4 v5 v6 v7 v8 v9 v10 v11 v12 v13 v14 v15 v16 v17 v18 v19 v20 v21 v22 v23 v24 v25 v26 v27 v28 v29 v30 v31 v32 v33 v34 v35 v36 v37 v38 v39 v40 v41 v42 v43 v44 v45 v46 v47 v48 v49 v50 v51 v52 v53 v54 v55 v56 v57 v58 v59 v60 v61 v62 v63 v64 v65 v66 v67 v68 v69 v70 v71 v72 v73 v74 v75 v76 v77 v78 v79 v80 v81 v82 v83 v84 v85 v86 v87 v88 v89 v90 v91 v92 v93 v94 v95 v96 v97 v98 v99 v100 v101 v102 v103 v104 v105 v106 v107 v108 v109 v110 v111 v112 v113 v114 v115 v116 v117 v118 v119 v120 v121 v122 v123 v124 v125 v126 v127 v128 v129 v130 v131 v132 v133 v134 v135 v136 v137 v138 v139 v140 v141 v142 v143 v144 v145 v146 v147 v148 v149 v150 v151 v152 v153 v154 v155 v156 v157 v158 v159 v160 v161 v162 v163 v164 v165 v166 v167 v168 v169 v170 v171 v172 v173 v174 v175 v176 v177 v178 v179 v180 v181 v182 v183 v184 v185 v186 v187 v188 v189 v190 v191 v192 v193 v194 v195 v196 v197 v198 v199 v200 v201 v202 v203 v204 v205 v206 v207 v208 v209 v210 v211 v212 v213 v214 v215 v216 v217 v218 v219 v220 v221 v222 v223 v224 v225 v226 v227 v228 v229 v230 v231 v232 v233 v234 v235 v236 v237 v238 v239 v240 v241 v242 v243 v244 v245 v246 v247 v248 v249 v250 v251 v252 v253 v254 v255 v256 v257 v258 v259 v260 v261 v262 v263 v264 v265 v266 v267 v268 v269 v270 v271 v272 v273 v274 v275 v276 v277 v278 v279 v280 v281 v282 v283 v284 v285 v286 v287 v288 v289 v290 v291 v292 v293 v294 v295 v296 v297 v298 v299 v300 v301 v302 v303 v304 v305 v306 v307 v308 v309 v310 v311 v312 v313 v314 v315 v316 v317 v318 v319 v320 v321 v322 v323 v324 v325 v326 v327 v328 v329 v330 v331 v332 v333 v334 v335 v336 v337 v338 v339 v340 v341 v342 v343 v344 v345 v346 v347 v348 v349 v350 v351 v352 v353 v354 v355 v356 v357 v358 v359 v360 v361 v362 v363 v364 v365 v366 v367 v368 v369 v370 v371 v372 v373 v374 v375 v376 v377 v378 v379 v380 v381 v382 v383 v384 v385 v386 v387 v388 v389 v390 v391 v392 v393 v394 v395 v396 v397 v398 v399 v400 v401 v402 v403 v404 v405 v406 v407 v408 v409 v410 v411 v412 v413 v414 v415 v416 v417 v418 v419 v420 v421 v422 v423 v424 v425 v426 v427 v428 v429 v430 v431 v432 v433 v434 v435 v436 v437 v438 v439 v440 v441 v442 v443 v444 v445 v446 v447 v448 v449 v450 v451 v452 v453 v454 v455 v456 v457 v458 v459 v460 v461 v462 v463 v464 v465 v466 v467 v468 v469 v470 v471 v472 v473 v474 v475 v476 v477 v478 v479 v480 v481 v482 v483 v484 v485 v486 v487 v488 v489 v490 v491 v492 v493 v494 v495 v496 v497 v498 v499 v500 v501 v502 v503 v504 v505 v506 v507 v508 v509 v510 v511
  refine key _ _ ?_
  ring
theorem c_256 : VoltaChallenge.c_256 := by
  intro v0 v1 v2 v3 v4 v5 v6 v7 v8 v9 v10 v11 v12 v13 v14 v15 v16 v17 v18 v19 v20 v21 v22 v23 v24 v25 v26 v27 v28 v29 v30 v31 v32 v33 v34 v35 v36 v37 v38 v39 v40 v41 v42 v43 v44 v45 v46 v47 v48 v49 v50 v51 v52 v53 v54 v55 v56 v57 v58 v59 v60 v61 v62 v63 v64 v65 v66 v67 v68 v69 v70 v71 v72 v73 v74 v75 v76 v77 v78 v79 v80 v81 v82 v83 v84 v85 v86 v87 v88 v89 v90 v91 v92 v93 v94 v95 v96 v97 v98 v99 v100 v101 v102 v103 v104 v105 v106 v107 v108 v109 v110 v111 v112 v113 v114 v115 v116 v117 v118 v119 v120 v121 v122 v123 v124 v125 v126 v127 v128 v129 v130 v131 v132 v133 v134 v135 v136 v137 v138 v139 v140 v141 v142 v143 v144 v145 v146 v147 v148 v149 v150 v151 v152 v153 v154 v155 v156 v157 v158 v159 v160 v161 v162 v163 v164 v165 v166 v167 v168 v169 v170 v171 v172 v173 v174 v175 v176 v177 v178 v179 v180 v181 v182 v183 v184 v185 v186 v187 v188 v189 v190 v191 v192 v193 v194 v195 v196 v197 v198 v199 v200 v201 v202 v203 v204 v205 v206 v207 v208 v209 v210 v211 v212 v213 v214 v215 v216 v217 v218 v219 v220 v221 v222 v223 v224 v225 v226 v227 v228 v229 v230 v231 v232 v233 v234 v235 v236 v237 v238 v239 v240 v241 v242 v243 v244 v245 v246 v247 v248 v249 v250 v251 v252 v253 v254 v255 v256 v257 v258 v259 v260 v261 v262 v263 v264 v265 v266 v267 v268 v269 v270 v271 v272 v273 v274 v275 v276 v277 v278 v279 v280 v281 v282 v283 v284 v285 v286 v287 v288 v289 v290 v291 v292 v293 v294 v295 v296 v297 v298 v299 v300 v301 v302 v303 v304 v305 v306 v307 v308 v309 v310 v311 v312 v313 v314 v315 v316 v317 v318 v319 v320 v321 v322 v323 v324 v325 v326 v327 v328 v329 v330 v331 v332 v333 v334 v335 v336 v337 v338 v339 v340 v341 v342 v343 v344 v345 v346 v347 v348 v349 v350 v351 v352 v353 v354 v355 v356 v357 v358 v359 v360 v361 v362 v363 v364 v365 v366 v367 v368 v369 v370 v371 v372 v373 v374 v375 v376 v377 v378 v379 v380 v381 v382 v383 v384 v385 v386 v387 v388 v389 v390 v391 v392 v393 v394 v395 v396 v397 v398 v399 v400 v401 v402 v403 v404 v405 v406 v407 v408 v409 v410 v411 v412 v413 v414 v415 v416 v417 v418 v419 v420 v421 v422 v423 v424 v425 v426 v427 v428 v429 v430 v431 v432 v433 v434 v435 v436 v437 v438 v439 v440 v441 v442 v443 v444 v445 v446 v447 v448 v449 v450 v451 v452 v453 v454 v455 v456 v457 v458 v459 v460 v461 v462 v463 v464 v465 v466 v467 v468 v469 v470 v471 v472 v473 v474 v475 v476 v477 v478 v479 v480 v481 v482 v483 v484 v485 v486 v487 v488 v489 v490 v491 v492 v493 v494 v495 v496 v497 v498 v499 v500 v501 v502 v503 v504 v505 v506 v507 v508 v509 v510 v511
  refine key _ _ ?_
  ring

end VoltaProofs
