# Cost, Area and Sum optimisation in Opus Magnum

Conventions for these notes:

- "Cited Findings" are sourced. A URL is a web source. A `local:` path is a file in this repo, read directly.
- "Inferences" are mine. Items tagged **[measured]** are numbers I computed from the local om-leaderboard checkout (commit cd466f08, last commit 2026-11-04). See the method note below.
- Technique names are only those used by the sources. Where I describe a machine rule, that rule is my translation, so it sits under Inferences.
- Blog quotes came through a page-summarising fetch tool. Treat numbers and names as reliable, but check exact wording before reprinting a quote. The cost/cycle/area figures in the "Surrendering Optimally" post were read from GIF filenames by that tool.

**Measurement method [measured].** I parsed 25,747 record filenames and 1,056 `.solution` files, covering 264 puzzles with non-overlap records. Those 1,056 files are four "corner" records per puzzle:

- **G-best**: min cost, ties by cycles then area.
- **C-best**: min cycles, ties by cost then area.
- **A-best**: min area, ties by cost then cycles.
- **S-best**: min cost+cycles+area.

Quantiles below are p10/p25/p50/p75/p90 across puzzles, or as labelled. Caveats:

- The repo holds frontier records, not all solutions.
- The 264 puzzles include the production chapter (561 records). The official Sum there uses instructions in place of area, so those puzzles are slightly mis-scored here.
- Van Berlo's Wheel (`baron` in files) counts as one arm in arm counts.

## What are the part costs, and what are the standard ways to cut cost?

### Takeaway
Min-cost play is a search for the sum of mandatory parts: one 20g arm, one copy of each needed glyph, and as little track as possible. The rest of the craft is reaching every glyph from very few access points. The price is huge cycle counts, with a median of 16x min cycles among best-cost records.

### Cited Findings

**Part prices**

| Part | Cost | Note |
|---|---|---|
| Single arm, lengths 1-3 | 20g | `arm1` |
| Double arm, tri-arm, hex arm | 30g each | `arm2`, `arm3`, `arm6` |
| Piston | 40g | |
| Track | 5g per segment | |
| Bonder, unbonder, calcification | 10g each | |
| Triplex bonder, duplication, projection, purification, animismus, dispersion, unification | 20g each | |
| Multi-bonder | 30g | |
| Disposal | 0g | |

- Source for the table: `local:om-core/src/chem.rs`. The local simulator reproduces cycles, cost and area exactly on 8,934 of 9,020 replayed records — `local:docs/RL_DESIGN.md`.
- The post on cost independently gives arm 20g, track 5g, bonder 10g, calcifier 10g, piston 40g, hex arm 30g, and says inputs and outputs are free — [Optimizing Cost](https://biggieblog.com/?p=1272).
- A shared track is charged once per track piece, not per arm — `local:om-core/src/sim.rs` (`solution_cost`).
- Cost is "the combined cost of all components" — [omsim metrics](https://events.critelli.technology/static/metrics.html).
- Pistons were made more expensive by a balance patch in the game's history — [Reaching Perfection](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/).

**Named techniques in the cost post** ([Optimizing Cost](https://biggieblog.com/?p=1272))

- **Cheaper, not Cheapest:** swap expensive parts in an existing design. Example: replace a piston with a regular arm on three tracks, then replace translations with rotations to drop a track. Hair Product went 60g, 40g, then 30g with no track.
- **Cheapest or Bust:** find the theoretical minimum first (an arm, every output, a way to make every atom), then add bonders and other glyphs only as required, and design the process to fit.
- **Solution space:** a target cost is impossible if no solution exists at that cost. Example: 50g Stamina Potion is provably impossible.
- **Access points:**
  - A basic arm has 6 access points with no track.
  - Two track raise this to 8 at length 1 and 12 at lengths 2 and 3.
  - Inputs, outputs and glyphs must be matched to reachable access points.
  - A two-tile bonder may be reachable at one arm length and not another.
- **Channels (attributed to Shadowcluster):** a length-L arm's lattice covers 1/L² of space, which splits the plane into channels. An arm base and its gripper must share a channel. Glyphs acting on individual atoms need access to every tile:
  - Animismus: 4 channels, so one arm and 4 track is the minimum.
  - Purification: 3 channels at either length.
  - Dispersion: 4 at length 2, 5 at length 3.
  - Unification: 3 at length 2, 5 at length 3.
- **Partial access:**
  - Bonding, debonding, calcification, duplication and projection work on multi-atom structures and do not need full access.
  - Projection's quicksilver side needs an isolated atom, but its metal side can sit in a larger molecule.
  - Example: 60g Surrender Flare puts metal-side glyph halves off-lattice.
  - Stated trade-off: this saves track but is harder to program and often raises cycles.
- **Input suppression:** inputs spawn only when fully uncovered. With multi-atom inputs, suppression lets an atom pass through the input glyph. Single-atom inputs cannot use it.
- **The C structure:** a C-shaped part of the output lets a single atom travel past a working partial product without collision, which solves ordering problems. General form: "any structure where an access point is surrounded by two access points on the same molecule."
- **Syrup tech:** when a bonder sits next to a debonder, a molecule stranded out of reach can be recovered by bonding it to something reachable. It also converts shapes and moves pieces past each other.
- **Zero-access glyphs:** glyphs placed where no gripper reaches them directly (Latch-hook Fireworks 80g, radius-2 hexagon layout, length-1 arm needed because longer arms cannot hold the triplex bonds).
- **Dubious Cost:** the gap between a theoretical lower bound and the best known build. Fragrant Powders is the only remaining dubious cost listed.
- **Fake Cost:** mechanism-only scoring (arm, track, wheel), as used in High Gloss Finish 2020.
- **Trackless cost:** Stamina Potion trackless record is 70g with two arms, against 60g with two track. In Ablative Crystal, two arms cost 5g more than a track-based solution but are the cheapest trackless result.

**Other sourced cost points**

- "Using only one arm is the basis of nearly all low-cost solutions" and many low-area ones — [Steam thread](https://steamcommunity.com/app/558990/discussions/0/1621724915778714100).
- **Stickwalking:** Hallojasper's 70g Celestial Thread avoided a C by attaching tin to the end of a much larger molecule, at about 15,360 cycles. reb's later looping C version cut that to less than half — [Optimizing Cost](https://biggieblog.com/?p=1272).
- Grab-point rule from the post on cost: "you need a grab point on each" — [MechA](https://biggieblog.com/?p=1521).
- Waste can buy simplicity: rebix's 140g Warp Fuel "built a 'C' shape to deal with the single atom" and hung all excess waste on it — [2023 recap](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/).
- Projection does not need a broken bond except to leave a tile for quicksilver: "The only reason one needs to break a bond is so that there is a tile to put quicksilver" — [Surrendering Optimally](https://biggieblog.com/surrendering-optimally/).
- One non-authoritative guide says to use one arm, add a piston if that fails, and add track only as a last resort — [9Puz](https://9puz.com/2418-opus-magnum-walkthrough/). It names no sources for this, and the **[measured]** data below contradicts the order.

### Inferences
- **[measured] Structure of G-best records**
  - Arms: 82.2% one arm, 97.7% at most two.
  - No G-best record uses a double, tri or hex arm.
  - Only 2.7% use a piston, against 41.3% with zero track and a median of 2 track.
  - Track therefore comes well before pistons, because a piston's 20g premium buys 4 track. This contradicts 9Puz.
  - Arm lengths: length 1 (44%) and length 2 (40%) dominate, length 3 is 3%. The rest are wheels (10%) and pistons.
  - Glyphs: 16.3% hold a duplicate glyph of the same type, so sharing a glyph is the norm.
  - Disposal appears in 12.9%, consistent with its 0g price.
  - Mechanism spend (arms plus track, wheel assumed 30g) is 20/20/30/40/60g.
- **Machine rules for cost** (my translation of the sources)
  1. **Lower bound.** Compute `LB = 20 + Σ price(required glyph)` from the element balance of reagents and products, plus channel-derived track minimums for animismus, purification, dispersion and unification. Stop descending when a found solution equals LB.
  2. **Cost ladder.** Iterate `cost_budget` upward from LB and enumerate layouts only under that budget. This is "Cheapest or Bust".
  3. **Peephole rewrites on a working machine** ("Cheaper, not Cheapest"):
     - piston → arm + track when it fits the 3-track pattern;
     - translation → rotation, then delete unused track;
     - two identical glyphs → one, by routing through it;
     - second arm → one arm plus a grab order change;
     - hex, tri or double arm → single arm, saving 10g (only valid where simultaneous grips are not needed).
  4. **Layout feasibility filter.** Build the set of access points per (arm length, track) and require every full-access glyph tile to lie on it, while partial-access glyphs need only one side on it.
  5. **Dead track.** Trim any track segment the arm never visits. This needs only a replay trace.
- Sharing one track between arms saves money only when both arms genuinely need it, since it is charged once per piece. That is a simple check in a mutation operator.

### Gaps
- Van Berlo's Wheel price: not given in any page I read, and `chem.rs` has no wheel entry. I assumed 30g from memory. The local simulator does not model it (no match for berlo, wheel or baron in `om-core/src/*.rs`), while 33 of 264 G-best records use one.
- No source gives a general formula for minimum cost per puzzle. The lower bound above is my reconstruction of "Cheapest or Bust".
- Channel counts are given only for the glyphs listed. No general derivation is stated beyond 1/L².
- Whether the "Cheaper, not Cheapest" rewrite list is complete: the post gives examples, not an exhaustive list.

## What are the standard ways to cut area?

### Takeaway
Area is the count of every hex that must stay clear, ever, including parts, atoms' swept paths, arm shafts and long-arm swings. It is a union set, so reusing the same hexes is free. The dominant low-area part is the piston, which retracts before swinging, and that is confirmed strongly by the records.

### Cited Findings

**Counting rules**

- "Essentially the area that counts are all the hexes that need to be kept clear for the solution to work" and "If you swing a large molecule around a long way, that's a lot of hexes that need to be clear" — [Steam: Area?](https://steamcommunity.com/app/558990/discussions/0/1742229167204417519/).
- The in-game area figure shows area used "thus far"; a player saw 21 before running and 24 after, because molecules passed over empty hexes — [Steam: area oddity](https://steamcommunity.com/app/558990/discussions/0/1483235412213706707).
- The local implementation of those rules reproduces 99% of replayed records — `local:docs/RL_DESIGN.md`. A hex counts once if it is in any of these (`local:om-core/src/sim.rs`):
  1. Static part footprint: glyphs, inputs, outputs, track and arm bases (`footprint`).
  2. Any spawned atom's hex.
  3. Each arm's base and shaft hexes at every rest position, for each gripper (`mark_arm_area`).
  4. Extra swing hexes when an arm of length 2 or more rotates (`swing_area`, ported from omsim's `record_swing_area`). Length 1 adds none.
  5. Any hex a moving atom's disc overlaps at the sampled points along its motion path.
- Area is measured at victory for the normal Area category. `areaINF` has a growth level for steady-state runs — `local:data/om-leaderboard/` JSON `score.areaINF`; [Tracking records](https://biggieblog.com/?p=836).
- Products, reagents and intermediates cost nothing but add area. Glyphs and mechanisms add both — [MechA](https://biggieblog.com/?p=1521).
- Height, width and minimum hexagon are all measures of the same area footprint — [omsim metrics](https://events.critelli.technology/static/metrics.html).

**Techniques**

- **Pistons:** "This typically makes pistons the MVP of area." "A piston can always retract before swinging, always staying within this 19 tile footprint." "That's far better than the longer arms ... that swing through a lot of area whenever they move." A piston has 18 access tiles without track — [MechA](https://biggieblog.com/introducing-mecha-the-opus-magnum-metric-of-your-nightmares/).
- **Half-access glyphs:** in PentaPig's 23-area Bicrystal Transceiver, "the bonder, debonder, and projector all can only be reached on one side by either of the arms", and the other side is filled by a molecule — [2023 recap](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/).
- **Disposal over purification:** "When not at the absolute limits of area, disposal is really very helpful" — [2023 recap](https://biggieblog.com/?p=869). Disposal occupies 7 hexes in the local model — `local:om-core/src/chem.rs`.
- **Loading the space with arms and connecting everything later:** fiesta0618's 74-area Biosteel Filament — [2023 recap](https://biggieblog.com/?p=869).
- **Bricks instead of sticks:** mr_puzzel's Waste Reclamation height win, titled "3 x 6 = 6 x 3" — [2023 recap](https://biggieblog.com/?p=869). This is a height result. It is included because it is a compact-shape idea.
- **Keeping mors around:** Specht98's Soothing Salve area win built 6 outputs "while keeping the Mors around", with grabs-at-nothing to cope with mors wherever it sits — [2022 recap](https://biggieblog.com/?p=299).
- **Cycles spent for area:** Film Crystal's 32-area winner took almost 5000 cycles and placed iron in the centre of the output. Shadowcluster found a 32-area one-arm design in playtesting — [2022 recap](https://biggieblog.com/?p=299).
- **Pivot on the input:** you "can pivot on the salt in the input, and then put a copper in place of the air" (Film Crystal) — [2022 recap](https://biggieblog.com/?p=299).
- **Waste chains blow up area:** a cost-minimal Latch-hook design reached over 20,000 area by chaining waste — [Optimizing Cost](https://biggieblog.com/?p=1272). A search snippet of the same post attributes the 20,000-area figure to Surrender Flare, so the puzzle attribution is uncertain.
- **Input suppression to spin large structures:** the 3-MechA solution built a structure at least 3 atoms thick and spun it with input suppression, with area under 100k — [MechA](https://biggieblog.com/?p=1521).
- **Mechanism Area:** "cost but harder", where only arms and track are scored — [MechA](https://biggieblog.com/?p=1521).
- **Wheel placement:** the fandom wiki snippet says glyphs, reagents or products can be placed under Van Berlo's Wheel, and that track under it gives access and reduces its area. This is a search snippet only, because the page fetch returned HTTP 402 — [fandom wiki](https://opus-magnum.fandom.com/wiki/Theorical_Best). It is unverified.
- Generic advice to keep arms off empty space, tuck glyphs against the work and reuse one bonder — [9Puz](https://9puz.com/2418-opus-magnum-walkthrough/). The advice is unsourced, but it agrees with the counting rules.
- "If you don't mind using an entire hextant of space, you can do some swinging and get that down to 17 instructions": area is a price paid for other metrics — [Rate and Instructions](https://biggieblog.com/?p=1736).

### Inferences
- **[measured] Structure of A-best records**
  - 93.2% hold a piston. Pistons are the great majority of all arms: 35% at length 1, 26% at length 2, 18% at length 3.
  - Arms: 69.7% one arm, 90.5% at most two. None use a double, tri or hex arm.
  - 31.8% have no track, and the median is 2 track.
  - Cost premium over min cost is small: 1.1/1.2/1.5/1.83/2.33x.
  - By contrast, the G-best's area is a median 2.46x min area (p90 86x).
  - Mechanism spend is 40/40/50/75/105g.
  - Taken together: min area is nearly "one piston plus a little track", and cost is a side effect.
- **Machine rules for area** (my translation)
  1. **Area is set union.** The marginal area of an action is `|newly touched hexes|`, and revisits cost 0. A search can score `Δarea` per action and bias towards rotations through already-touched hexes.
  2. **Retract before swing.** In a piston tape, insert retract before any rotate and extend after, whenever length is above 1. Because swing marks apply only at length 2 or more, this strictly removes the swing hexes (`sim.rs`). It adds about 2 instructions and some cycles per pivot.
  3. **Arm substitution.** Length-2 or length-3 `arm1` → piston of the same reach: +20g, area down. For a Sum objective this pays only if it saves over 20 hexes plus cycles.
  4. **Carried-shape order.** Rotate small sub-molecules, not finished ones. Attach large pieces last. Any full 360° of a long molecule marks a ring that a smaller molecule would not touch.
  5. **Waste control.** Never let a waste chain grow without bound: add a disposal glyph (0g, 7 hexes) once its footprint beats the waste's sweep, or re-use spent atoms, as in mors-keeping.
  6. **Pack glyphs inside the swing ring.** Glyph tiles that are already in the arm's or molecule's sweep cost zero extra area. So a compaction pass can move glyphs into hexes already touched, with half-access placement as the tight limit. Verify by replay.
- "Wheel builds" in the sense of "molecule rotates around a central pivot" fit the union rule, because all motion stays inside one annulus. No source I read uses that term, and "wheel" in the sources I read refers to Van Berlo's Wheel only. Do not treat "wheel build" as a named expert term.
- **[measured]** Area tail on cost-minimal records is severe: G-best area p90 is 2,338, p99 about 20,392, max 40,939. A-best and G-best are in tension only on waste-heavy puzzles (G-best area / min area p50 is 2.46, p90 is 86).

### Gaps
- I found no dedicated expert write-up on area comparable to the cost post, and none in the blog's post list up to 2026-05. Area technique here is pieced together from tournament recaps.
- The exact omsim sampling rule for atom sweep is known only through the local port. Fetches of omsim's README failed (404), and 39 local records still differ in area by up to ±4 — `local:docs/RL_DESIGN.md`.
- Grabs on Van Berlo's Wheel area behaviour are unverified.

## How do experts think about Sum, and what do Pareto frontiers look like?

### Takeaway
Sum is cost + cycles + area, unweighted and measured at victory. Experts treat it as a balance metric that is decided by tiny margins. The Sum optimum is a mid-frontier machine and almost never a corner: typically 2 to 7 arms, with about half of the Sum being gold and a third cycles.

### Cited Findings

**Definition and category**

- `SUM3A = Sum("Sum", COST, CYCLES, AREA)`, `SUM3I = Sum("Sum", COST, CYCLES, INSTRUCTIONS)` for production, `SUM4 = Sum("Sum4", COST, CYCLES, AREA, INSTRUCTIONS)` — [OmMetric.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmMetric.kt).
- `SUM(VICTORY_AREA, NOVERLAP, SUM3A)`, `SUM_P(VICTORY_PROD, NOVERLAP, SUM3I)`, `SUM4(VICTORY_AREA, NOVERLAP, SUM4)`. Overlap variants are `OSUM`, `OSUM_P` and `OSUM4` — [OmCategory.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmCategory.kt).
- Sum is community-invented: "Add up cost, cycles, and area" and minimise — [2023 recap](https://biggieblog.com/?p=869).

**How experts view it**

- "Sum is a nice metric for players who don't enjoy the process of chasing any individual metric to its extreme" — [2022 recap](https://biggieblog.com/?p=299). A winning Sum solution on Soothing Salve "attempts to balance between all 3" — [2022 recap](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/).
- Sum4 "effectively punishes" behaviour that needs extra instructions, which leaves well-behaved looping solutions. Example: Goodbye Galaxy's Biosteel Filament, 205 + 97 + 106 + 61 = 469, and only 4 people were under 500 — [2023 recap](https://biggieblog.com/?p=869).
- Sum margins are tiny: 279 beat 280 in 2023 Week 1, and 438 beat 439 in 2022 Potent Painkillers — [2023 recap](https://biggieblog.com/?p=869); [2022 recap](https://biggieblog.com/?p=299).
- "TI and Sum were allowed to just throw atoms away if they caused problems, but RI needed to use all of them perfectly" — [Rate and Instructions](https://biggieblog.com/?p=1736).
- Metrics that are hard by design: "The creative metrics like TI, sum, period, height, all have done a reasonable job making the game hard without making it hard to play the game" — [2023 recap](https://biggieblog.com/?p=869).

**Frontier mechanics**

- The Pareto frontier is the subset "that cannot be improved on any axis without sacrificing something along another"; a solution is eliminated only if another is better or equal on everything — [Tracking records](https://biggieblog.com/?p=836).
- Metrics carry measure points: cost and tracklessness at start, most at `@6`, rate at `@INF`. Solutions sit in separate manifolds compared only internally — [Tracking records](https://biggieblog.com/?p=836).
- Manifold source: `VICTORY_AREA("@aV", ..., listOf(OVERLAP, COST, CYCLES, AREA, LOOPING, INSTRUCTIONS, TRACKLESS))` and `INFINITY_AREA("@a∞", ..., listOf(OVERLAP, COST, RATE, AREA_INF, INSTRUCTIONS, TRACKLESS))`, with analogues for height, width, bounding hex and production — [OmScoreManifold.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmScoreManifold.kt).
- Score strings: humans `15g/34c/56a/78i/3h/4w/8b/OTL@V 15g/34r/57a''/78i/6h'/7w/9b/OT@∞`, machines `15g-78i-34c-56a-3h-4w-8b[-34r-57a2-6h1-7w-9b]-OTL` — [OmScore.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmScore.kt).
- Local record form: `PUZZLE_<score>.json` (fields cost, instructions, overlap, trackless, cycles, area, height, width, boundingHex, looping, rate, areaINF and more, plus dataLink and displayLink) beside `PUZZLE_<score>.solution` — `local:data/om-leaderboard/TOURNAMENT_2024/CHUNKY_MORS/`.
- Categories are lexicographic chains, for example `GC = COST, CYCLES, AREA`, `AC = AREA, CYCLES, COST`, and `GX = COST, PRODUCT_CA` — [OmCategory.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmCategory.kt).
- Tiebreak form: "area ties are broken by cycles, then cost" (ACG) — [MechA](https://biggieblog.com/?p=1521).
- "A cost or area puzzle will typically be decided by tiebreakers" because almost everyone reaches the same few low values — [2023 recap](https://biggieblog.com/?p=869). Bounds were rarely final: F43nd1r's 44-area Radio Receivers beat an assumed near-limit 59 by far, at 7 below next-best 51 — [2022 recap](https://biggieblog.com/?p=299).

**Frontier shape, sourced examples**

- The puzzle of that post (my fetch did not state its name; the title suggests Surrender Flare): 110g/48c/32a low-cost non-optimal, 340g/17c/93a cheapest known 17, 420g/16c/128a cheapest 16, 475g/16c/125a smallest 16, 620g/16c/133a first 16. "The smallest is a mere 3 area smaller than the cheapest" — [Surrendering Optimally](https://biggieblog.com/surrendering-optimally/).
- The last cycles get steep: 1400g at 39c against 3095g at 38c on the final level, "the most expensive single cycle in the game" — [Reaching Perfection](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/).
- kaliuresis's "We have berlo at home" won with under 2,000 cycles at min cost, while "who" built an extended C at over 12,000 cycles at the same cost — [Optimizing Cost](https://biggieblog.com/?p=1272).
- Winners often get a metric's tiebreaker from a different design: PentaPig's 50-area Hydroponic Solution beat rebix's 52 and zorflax's 59 at min cost — [2023 recap](https://biggieblog.com/?p=869).

### Inferences
- **[measured] Corner trade-offs (ratio to the per-puzzle minimum of that metric, p10/p25/p50/p75/p90)**

| Record | Cost / min | Cycles / min | Area / min |
|---|---|---|---|
| G-best (min cost) | 1 | 5.1 / 9.0 / 16.1 / 29.3 / 59.5 | 1.12 / 1.74 / 2.46 / 8.66 / 86.2 |
| C-best (min cycles) | 2.79 / 4.06 / 7.48 / 15.0 / 22.0 | 1 | 1.29 / 2.27 / 4.30 / 7.38 / 10.8 |
| A-best (min area) | 1.1 / 1.2 / 1.5 / 1.83 / 2.33 | 5.37 / 10.2 / 17.9 / 34.0 / 48.0 | 1 |
| S-best (min Sum) | 1.57 / 1.89 / 2.40 / 3.07 / 3.75 | 1.36 / 1.74 / 2.38 / 3.53 / 4.32 | 1.15 / 1.31 / 1.76 / 2.18 / 2.56 |

- **[measured] Sum composition and level**
  - Median share of Sum: cost 49.7%, cycles 34.7%, area 15.5%.
  - Absolute S-best (p10/p50/p90/p99/max): Sum 203/366/549/729/948, cost 95/170/260/410/475, cycles 62/115/212/316/373, area 24/57/96/180/266.
  - S-best over the sum of the three per-metric minima: 1.52/1.76/2.23/2.70/3.11. That is roughly the "price of balance", and any Sum lower bound built from minima is loose by this factor.
  - S-best over the best corner's Sum: 0.33/0.41/0.55/0.73/0.85. Corners are poor Sum solutions; the best corner is about 1.8x worse at the median.
  - S-best coincides with a corner value rarely: min cost in 1 puzzle, min cycles in 6, min area in 2 of 264.
- **[measured] From G-best to S-best** (p10/p50/p90/p99/max): spends +40/+95/+180/+310/+350g and saves 169/640/2,284/7,370/19,930 cycles. From S-best to C-best: saves 25/62/127/214/264 cycles for +70/+355/+1,295/+2,505/+3,275g. The frontier is sharply convex: using ratios of medians, the return is about 6.7 cycles per gold going from G-best to S-best, and about 0.17 cycles per gold going on to C-best, so Sum sits at the knee.
- **Consequence for an objective:** the knee is where the marginal rule "1g = 1 cycle = 1 hex" holds. Adding a 20g arm is a Sum win only if it saves over 20 cycles plus area, and the data says that around S-best this flips over quickly.
- **Consequence for a learner:** cost is half of Sum, so value estimates that underweight parts will misjudge designs. Seeding from low-cost layouts looks reasonable, though I have not tested it.
- A monotone combination of Pareto metrics always has its optimum on the frontier, so a local Pareto archive in the same `@V` manifold (cost, cycles, area, plus looping, instructions, trackless flags) contains the Sum best, and every lexicographic category's best. Archive that set rather than a single scalar. A record must carry its manifold, so `@V` and `@∞` numbers are never compared.

### Gaps
- I found no written expert guide specifically on Sum. Their approach is inferred from recaps and records.
- 2024, 2025 and 2026 tournament recaps: none found. The blog's list shows no recap post after 2023, and those years appear only in side mentions ([MechA](https://biggieblog.com/?p=1521), [Rate and Instructions](https://biggieblog.com/?p=1736)). Reddit could not be fetched.
- zlbb.faendir.com itself is a client-rendered app. The fetch returned only the page title, so the frontier visualiser and docs were not read. Category definitions come from its source code instead.
- No source publishes an aggregate frontier shape. The table above is my own analysis.

## Which structural patterns recur in the best low-Sum solutions?

### Takeaway
The records show one clear low-Sum archetype: a few arms (median 4, never one), often a single length-1 hex arm working as the central hub in over half of all puzzles, with little or no track and duplicate glyphs where they pay. Sources describe the recurring process ideas but not a named Sum archetype.

### Cited Findings
- Sum winners are described only in passing: mr_puzzel's 438 with "particularly beautiful" ring assembly, ebonnov's Soothing Salve — [2022 recap](https://biggieblog.com/?p=299).
- "Prebuilding": SpiritualShampoo's 54-cycle Warp Fuel batched six half-products in the first 24 cycles — [2023 recap](https://biggieblog.com/?p=869). This is a cycle record, included because it is the clearest statement of the batch idea.
- Tarcles, `(tracks + arms) * cycles`, is a near cousin of low Sum: Haxton won Lubricating Solvents with 2 arms, no track, 52 cycles — [2022 recap](https://biggieblog.com/?p=299).
- The same recap's key idea on that puzzle: "two of each input, bonded together in the proper way, had all the atoms in the right place for outputs" — [2022 recap](https://biggieblog.com/?p=299). In other words, plan the atom balance first.
- W's symmetric 17-cycle design from the same post is "completely trackless as well as symmetric", at 340g/93a; symmetric double pipelines appear as a cheap, low-area way to double throughput — [Surrendering Optimally](https://biggieblog.com/surrendering-optimally/).
- Each handoff costs a cycle: the +3 pipeline "has 3 handoffs" — [Surrendering Optimally](https://biggieblog.com/surrendering-optimally/).
- "Accepting waste ... drastically simplified the problem space" — [Battling the World](https://biggieblog.com/battling-the-entire-world-in-opus-magnum/).
- Bonding everything at the final step, as in Hydroponic Solution's "bonding all of the water on at the final step" (a 315g cycles idea) — [2023 recap](https://biggieblog.com/?p=869).

### Inferences
- **[measured] Structure of S-best records**
  - Arms including wheels, p10/p25/p50/p75/p90: 2/3/4/6/7.
  - **No S-best record uses one arm**, and only 11% use at most two.
  - 53.4% hold a hex arm, almost all at length 1 (14.6% of all S-best arms are `arm6` length 1, 1.6% length 2).
  - 4.5% hold a tri-arm, 2.3% a double arm, 8.3% a piston.
  - The remaining arms are plain `arm1`: length 2 32.5%, length 1 30.5%, length 3 13%.
  - Track p50 is 2, and 35.2% have none.
  - Glyphs p50 is 5 against 3 for G-best (S minus G glyph delta: -1/0/1/3/5). 62.5% hold a duplicate glyph. Arms delta: +1/+2/+3/+4/+6.
  - Disposal in 19.3%.
  - Mechanism spend is 60/80/110/145/175g.
- **Reading of the hex-arm pattern.** At 30g, an `arm6` length 1 has six grippers, a rotation in 1 cycle, and no swing area, which is cheaper than two `arm1` (40g). It is the only multi-arm that appears at scale. I read the common form as: the length-1 hex arm carries atoms or partial molecules round a tight ring past glyphs, with plain arms feeding or extracting. That matches the examples, e.g. `CULTIVATION_TONIC` S-best = hex arm + 2 single arms, no track, 110g/104c/58a; `COURAGE_POTION` = hex arm + 1 arm, 70g/55c/19a; `GREEN_VITRIOL` = hex arm + 2 arms + 4 track, 140g/125c/27a. The other common form is 4 to 5 single arms (`MARTIAL_REGULUS`, `POTENT_POTABLES`). I have not inspected tapes to prove the hub role.
- **Contrast of archetypes [measured]:**

| Corner | Median arms | Median track | Median glyphs | Multi-arm share | Piston share |
|---|---|---|---|---|---|
| G-best | 1 | 2 | 3 | 0% | 2.7% |
| A-best | 1 | 2 | 4 | 0% | 93.2% |
| S-best | 4 | 2 | 5 | 56.8% | 8.3% |
| C-best | 14 | 12.5 | 11 | 53.4% | 37.9% |

- **Build-in-place versus assembly line.** The data supports only an indirect reading. Sum records have low track (median 2) and low area (median 57), so parts are built close to where they leave, with no long transport. "Assembly line" and "build-in-place" are not terms in the sources I read, and I did not classify layouts by flow.
- **Machine rules for Sum** (my translation)
  1. Seed search with hex-arm + k single arms for k = 1, 2, 3 and with 4 to 5 single arms, not one-arm or many-arm seeds.
  2. Give the mutation set a "glyph duplication" move and a "replace 2 `arm1` with one `arm6` length 1" move.
  3. Start from a G-best layout and insert parallelism until the marginal saving falls below price.
  4. Bias length-1 arms, since swing area is 0 and rotations are cheap.
  5. Stop at the sixth output. S-best need not run on (next section) but usually does.
- Puzzle-specific variance is large, so these seed priors need the puzzle's atom count. Scale them with output size; I did not test how.

### Gaps
- No source names a canonical low-Sum design. The archetype is from aggregate records.
- I measured parts, not motion. Cycle share per arm, batch sizes and whether a hex arm is a hub or a shuttle were not extracted. The `opus-lab verify` replay could do this, but that was out of scope here (read-only, no heavy runs).
- Whether "assembly line vs wheel" is a distinction experts use: no source found.

## Which tricks exploit the rules, and which are legal?

### Takeaway
Standard categories, including Sum, exclude overlap and nothing else of note: non-looping machines, crash-after-win, waste dumps, and input suppression are all legal. Overlap solutions live in their own O categories and our pipeline must keep rejecting them for standard Sum. Trackless and bounded are extra categories, not exploits.

### Cited Findings

**Overlap**

- Editor checks "aren't performed when you load a solution from a file", so parts can be overlapped by editing files. It was once seen as cheating, then leaderboards expanded "to accept overlap solutions for all metrics" — [Different Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/).
- "O meant that the solution would not eliminate legitimate solutions that didn't overlap parts"; overlap solutions get their own place — [Tracking records](https://biggieblog.com/?p=836).
- `NOVERLAP = Not(OVERLAP)` is a filter on all the standard categories. `OGC`, `OCX`, `OAC`, `OIC`, `OSUM`, `OSUM4` and `OTI` use `ANYTHING_GOES` — [OmCategory.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmCategory.kt).
- omsim's overlap metric: "places each part in the solution, counting each hex of area that is placed on top of an existing part's area" — [omsim metrics](https://events.critelli.technology/static/metrics.html).
- Our compiler rejects overlap: `"parts overlap at"` — `local:om-core/src/sim.rs`.
- Cheaters are expected to use Hermit Mode, which "disables steam submissions" — [Tracking records](https://biggieblog.com/?p=836).

**Trackless, bounded, height and width**

- "T meant a solution could not be eliminated by solves that contain track" — [Tracking records](https://biggieblog.com/?p=836). Categories: `TG`, `TC`, `TIC`, `TIR`, `TG_P`, `TC_P`, and overlap variant `OTI` — [OmCategory.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmCategory.kt).
- `T` is a modifier measured at start, with `reverseOrder = true`, so trackless sorts as better — [OmMetric.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmMetric.kt).
- **Bounded:** `BG(VICTORY_BHEX, NOVERLAP, BOUNDING_HEX, COST, CYCLES)`, `BC`, and `BR` at infinity. These minimise a bounding hex — [OmCategory.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmCategory.kt). omsim's closest entry is "minimum hexagon": "the side length of the smallest axis-aligned regular hexagon containing the area footprint" — [omsim metrics](https://events.critelli.technology/static/metrics.html).
- Height: "the length of the area footprint perpendicular to each axis", smallest returned. Width doubles the smallest parallel length — [omsim metrics](https://events.critelli.technology/static/metrics.html).

**Win-screen and steady-state rules**

- Scores are assigned at the "you win" screen, usually when the machine drops its 6th output, and a machine may crash afterwards — [Different Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/). A solution need only bring up the completion screen to count — [r/opus_magnum wiki mirror](https://axebps-redlib.hf.space/r/opus_magnum/wiki/index), search snippet only.
- "RA abuse" and "RC abuse" exploit the gap between win-screen and infinite-time measurement; the outcome of the debate was a looping flag that lets looping solutions survive even when beaten by a non-looping one — [Tracking records](https://biggieblog.com/?p=836).
- `LOOPING` is a `@V` modifier ("somewhere between @1 and @INF") — [OmScore.kt](https://raw.githubusercontent.com/F43nd1r/zachtronics-leaderboard-bot/master/src/main/kotlin/com/faendir/zachtronics/bot/om/model/OmScore.kt).
- Throughput requires a solution to run forever, proved by identical board contents across a tape loop — [Different Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/).
- Arms may idle before running instructions, and that is legal: "Every arm is perfectly happy to wait before it begins executing instructions" — [Different Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/).
- A now-patched superglitch was an exploit — [Tracking records](https://biggieblog.com/?p=836). The page does not define it.
- Bot pipeline: check tracks, check overlap, compute cost and instructions, run to six outputs, then find steady state for rate and infinite-area values. Solutions that crash, desync or use computational tricks get no `@INF` score — [Tracking records](https://biggieblog.com/?p=836).
- Community-side tournament rules: challenges can add constraints, e.g. mechanism-only metrics strip glyphs from scoring (MechA, Fake Cost) — [MechA](https://biggieblog.com/?p=1521), [Optimizing Cost](https://biggieblog.com/?p=1272).
- Huge waste in motion may need mods to run, a concern raised by SpiritualShampoo — [MechA](https://biggieblog.com/?p=1521).

**Instructions**

- Sum4 counts instructions and so penalises non-looping tricks — [2023 recap](https://biggieblog.com/?p=869). omsim's instructions metric "counts each instruction like the game does, expanding repeat and reset instructions" — [omsim metrics](https://events.critelli.technology/static/metrics.html).

### Inferences
- **Legality table for our standard Sum target (mine, from the above)**

| Trick | Standard Sum | What to do |
|---|---|---|
| Overlapping parts | Illegal (O category only) | Keep rejecting at compile |
| Crash or jam after 6th output | Legal | Stop eval at victory |
| Non-looping tape | Legal, loses L flag | Track L separately |
| Waste chain | Legal, pays in area | Score normally, watch for huge states |
| Disposal, 0g | Legal | Include in layout moves |
| Input suppression | Legal | Simulator must honour spawn check (it does) |
| Partial and half access, syrup tech | Legal | Allow off-lattice glyphs |
| Stalls before first instruction | Legal | Allow leading no-ops |
| Patched superglitch | Illegal | Do not model; re-check if a sim bug produces a sudden gain |
| Trackless, bounded | Not exploits, separate categories | Compute flag and bounding hex for archive |

- **[measured] What overlap would buy.** Ratio of best overlap record to best legal record: cost p50 1.00, cycles 0.54, area 0.68, Sum 0.76 (Sum p10/p25/p50/p75/p90 = 0.54/0.64/0.76/0.89/1.11, over 244 puzzles). Above 1 just means no good O record is held. So a search that accidentally permits overlap would appear about 24% better on Sum. Any sudden jump of that size should be audited.
- **[measured] Trackless premium.** On 264 puzzles, the min-cost trackless record is 0/0/5/10/20g over min cost, equal in 48.1% of puzzles. Best trackless Sum is 1.00/1.00/1.10/1.34/1.63x best Sum. So 35.2% of S-best records are trackless outright, and T is a low-cost constraint on most puzzles but not all.
- **[measured] Looping premium.** Best looping Sum is 1.00/1.00/1.00/1.00/1.02x best Sum, and 199 of 264 S-bests are looping (93 trackless). Non-looping tricks barely help Sum, so a looping-only search would lose almost nothing. This contrasts with cycles (C-best looping 155 of 264). Note the flag only needs a loop somewhere, not perfect throughput.
- Validating our own generated solutions in the bot's order would keep results comparable: compile (overlap check), then cost and instructions, then run to victory, then steady state only if loop-related categories matter.
- **[measured] Eval cap risk.** `EvalOpts` defaults to `max_cycles: 3000` (`local:om-core/src/sim.rs`). 16 of 264 G-best and 15 of 264 A-best records exceed that (max 20,202 and 22,426 cycles). S-best max is 373 cycles, so Sum is unaffected, but a future pure cost or area pass would be capped.

### Gaps
- The zlbb site's own human-readable rules page was not readable (client-rendered). The linked Google Doc on looping was not fetched, so the exact L definition is unconfirmed.
- Definition of "superglitch": not given in the page read.
- `OVERLAP` in the Bounded categories: `BG`, `BC` are `NOVERLAP`; I found no separate overlap bounded category in the list.
- Whether a future leaderboard change alters these: the enum shows copyright 2026 but no changelog was read.

## Tournament write-ups: what lessons do they state about optimisation?

### Takeaway
The recaps say that low-cost and low-area are crowded and decided by tiebreakers, that accepted limits keep breaking, that waste is often the cheapest simplifier, and that top results cost tens of hours. Nothing says one general recipe wins.

### Cited Findings
- Ties and tiebreakers: "A cost or area puzzle will typically be decided by tiebreakers" — [2023 recap](https://biggieblog.com/?p=869). Examples: Grimmy's cost tiebreak at 370g on Hydroponic cycles, a 47-cycle tie on Probe Module "won the cost tiebreak", fiesta0618's same-LexC loss to lower area — [2023 recap](https://biggieblog.com/?p=869). In Radio Receivers: "The winning solution would be whoever got 81 cycles the smallest" — [2022 recap](https://biggieblog.com/?p=299).
- Accepted bounds fall: "bounds were rarely final", e.g. 44 versus an assumed near-59 area — [2022 recap](https://biggieblog.com/?p=299). "Perhaps the 38c of the future will be smaller" and "I'm certain that in the coming days, we will find some improvements to the cost and area secondary" — [Reaching Perfection](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/).
- Playtest solutions sometimes beat every submission: Shadowcluster's 32-area one-arm Film Crystal — [2022 recap](https://biggieblog.com/?p=299).
- Waste is a tool: disposal "really very helpful" when not at the limit of area; rebix's C — [2023 recap](https://biggieblog.com/?p=869). Accepting waste "drastically simplified the problem space" — [Battling the World](https://biggieblog.com/battling-the-entire-world-in-opus-magnum/).
- Effort: top solves came from "tens of hours of effort by a player" — [2023 recap](https://biggieblog.com/?p=869).
- Sum and TI are standard fare for tournaments ("community metrics which by this point were standard fare") — [Rate and Instructions](https://biggieblog.com/?p=1736).
- Tournament scoring: 2022 used points of up to 10 by quality. In 2023 metric points were removed because "you would get 80% of the available metric points no matter where you ranked". Rank points were fixed by `300 / (rank + 29)`, so first gets 10 — [2022 recap](https://biggieblog.com/?p=299); [2023 recap](https://biggieblog.com/?p=869).
- Mathematical planning first: balance inputs and outputs before layout ("METHOD" on Lubricating Solvents; "43 inputs, taken over the course of 86 cycles, can perfectly make 7 outputs" on Bicrystal Transceiver) — [2022 recap](https://biggieblog.com/?p=299); [2023 recap](https://biggieblog.com/?p=869).
- Cost at speed is often found afterwards by modifying a record: Grimmy's cheapest 16 is a small modification of mr_puzzel's machine — [Surrendering Optimally](https://biggieblog.com/surrendering-optimally/).

### Inferences
- A crowded minimum means that exact tiebreak order matters more than an extra point of the main metric. For a target category, the search's objective should be the category's full lexicographic tuple, not a scalar.
- The recaps support a two-phase search: reach a working machine, then polish it with local rewrites, because records improve mostly by modifying prior records.
- Records are not proofs of optimality. A "gap" between our result and a record means little unless a lower bound also exists.
- Humans spend tens of hours per puzzle-metric. With machine time at about 0.50/hour (user memory), matching a top record is a cost question, not just a capability question. A corner-level target and a Sum target have very different difficulty, and a cheap check (does the seed reach near-median S-best?) should precede long runs.

### Gaps
- No 2024-2026 write-ups found, as noted. Those tournaments' records are in `local:data/om-leaderboard/TOURNAMENT_2024` to `TOURNAMENT_2026`, but there is no accompanying text.
- YouTube: I did not search it. Videos cannot be read through the available tools, and "Combining Rate and Instructions" says the 2026 tournament's streams exist.
- r/opus_magnum: reddit.com is blocked for the fetch tool, and I only saw mirror snippets.
- Steam community guides: I read only two discussion threads and no full guides. The search found no guide dedicated to cost or area optimisation.
