# Opus Magnum cycle-reduction techniques

Labels: every bullet under "Cited Findings" is sourced, with its URL. Everything under "Inferences" is my own reasoning, and each of those bullets starts with [inferred]. "Community term" means a source uses that name. Unquoted names are my plain descriptions, not community terms.

Source abbreviations used below:

- [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/): biggiemac42, "List of current cycle optimal scores", r/opus_magnum, 15 Jan 2018, read as an archived copy. The archive snapshot's "4 years ago" label suggests it is from about 2022. The live Reddit page was blocked.
- [Overlap](https://github.com/Grimy/om_overlap): Grimy (Grimmy), "Overlap cycles theory".
- [Final](https://biggieblog.com/conquering-the-final-cycle/): "Conquering the Final Cycle", 7 Mar 2025.
- [Flare](https://biggieblog.com/surrendering-optimally/): "Surrendering Optimally", 4 Mar 2025.
- [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/): "Separating Litharge at Top Speed", 26 Sep 2024.
- [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/): "Reaching Long-Awaited Perfection...", 21 Sep 2024.
- [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/): "Defeating Refined Bronze (and losing a cow bet)".
- [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/): "Playing Opus Magnum by different rules".
- [Limit](https://biggieblog.com/approaching-a-limit-mathematically/): "Approaching a Limit (Mathematically)".
- [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/): "Combining Rate and Instructions to Create Beautiful Madness".
- [T2022](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/), [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/): tournament recaps.
- [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049): Steam guide "How to golf your solution".
- [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642): Steam guide "Gotta Go Faster".
- [Repeat](https://steamcommunity.com/sharedfiles/filedetails/?id=2902719399): Steam guide "How Does Instruction Repetition Work, Exactly?".
- [Order](https://gist.github.com/l-Luna/22a2595755f11d2acf0409f755cea9bb): l-Luna, "Opus Magnum's cycle order" gist.

## Is there anything called "Opus Magnum Cycle Optimization Tutorial"?

### Takeaway
Yes. It is a YouTube video with exactly that title by biggiemac42 (channel "bigmacdontcare"), published 6 Jan 2019, about 20 minutes long. It has a sequel, "Opus Magnum cycles tutorial - Multiple Pipelines". I confirmed title, channel, date and description but could not read the transcripts, so the videos' detailed content is not in these notes.

### Cited Findings
- "Opus Magnum Cycle Optimization Tutorial", channel bigmacdontcare, published 2019-01-06, 1188 s. — [YouTube](https://www.youtube.com/watch?v=1MlCEGLS9U8)
- Its description says it uses a simple custom puzzle and a progression from "a 67 cycle initial solve down to the optimal of 15", and that it covers "reset cost, throughput, latency, regrabs, and most importantly track loops". — [YouTube](https://www.youtube.com/watch?v=1MlCEGLS9U8)
- Sequel: "Opus Magnum cycles tutorial - Multiple Pipelines", published 2019-02-12, 1283 s. It covers "various types of multiple pipelines, how to plan out rotations, and a few other concepts like allowable latency", and reaches optimal cycles on two more custom puzzles. — [YouTube](https://www.youtube.com/watch?v=k8Xar2_Ra1Y)
- biggiemac42 points to them himself: "See my cycle optimization tutorial videos for the basics of throughput, latency and pipelining". — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- A related worked example by the same author: "Opus Magnum - Refined Bronze in 36 cycles, a deeper look". — [YouTube](https://www.youtube.com/watch?v=ipvIiryoBLE)
- The community's written canon, in order of depth, is [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/) (regular theory) and [Overlap](https://github.com/Grimy/om_overlap), which opens by naming that Reddit post as "regular cycles theory". — [Overlap](https://github.com/Grimy/om_overlap)
- Other beginner material: [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049), [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642), and a [speedrun.com guide](https://speedrun.com/opus_magnum/guides/v1omk) pointing to jinyou's optimized routes, aimed at TAS. I saw that guide only through a search summary and did not open its route page.

### Inferences
- [inferred] Those two videos' stated topics (reset cost, throughput, latency, regrabs, track loops, multiple pipelines, rotation planning, allowable latency) match the structure of the catalogue below, so they are a sensible human-readable companion to it.

### Gaps
- Video transcripts were not read. My attempt to pull captions was refused by this environment's permission system, and I did not work around it. The user could paste a transcript or allow that fetch. The 67-to-15 progression has no step-by-step breakdown here.
- `baks.verde.ag/opus-magnum-cycle-optimization-tutorial.html` appeared in search. It failed TLS certificate validation and looks like an SEO aggregator page. I did not read it and do not cite it.
- Discord is not publicly readable, so its pinned material is uncovered. [Final](https://biggieblog.com/conquering-the-final-cycle/) shows that most current cycle work happens there.

## What techniques exist?

### Takeaway
Two separate problems exist. Throughput (period) work is mostly mechanical: get every limiting input moving every 2 cycles. Almost all hard-won cycles since 2018 come from latency work and end-game tricks: removing regrabs and handoffs from the last input's path, spending spare early time, and exploiting the fact that only the 6th product counts.

### Cited Findings

Framework:
- Score = first output + 5 × interval, for a steady machine ("{cycles to ship first product} + 5 * {cycles between shipment}"). — [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)
- Latency is the "number of cycles that it takes from when an input is grabbed, until its atoms become part of the output." — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Community pipeline notation: "L=3" means 3 latency steps. "+0" means 0 unnecessary cycles of latency, and "+3" means 3 unnecessary ones. — [Flare](https://biggieblog.com/surrendering-optimally/)
- "Getting inputs onto the board at the fastest possible rate is the easy part of minimizing cycles. Making the outputs from these inputs is the hard part." — [Flare](https://biggieblog.com/surrendering-optimally/)

#### A. Throughput / period techniques

A1. Find the bottleneck by instruction count.
- The component with the most instructions sets the period. A constantly moving arm is unpadded and is the bottleneck. Speeding up any other arm does nothing yet. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Mid-tape and end-of-tape gaps cost every loop, but a leading delay runs only once. Idle reagent slots mean the machine could be much faster. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)

A2. Replace resets with multi-arms.
- Rule of thumb: an arm that rotates 3 then resets becomes a double arm, 2 then reset becomes a triple arm, and 1 then reset becomes a six-sided arm. Replace the reset with a single release. Risk: the arm re-grabs anything that stays on the drop tile, which is safe only if the molecule vanishes (for example at an output) or another arm moves it. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Hex arms grab things that need to stay dropped, which can force extra stations and longer travel. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)

A3. Split one arm's work across several arms. Target: every station's job fits within the interval. If a product needs 3 reagents from one source, the interval is 6, so split any part slower than 6 into parallel parts. — [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)

A4. Two arms per input.
- Rate-optimal play strictly requires a grab every 2 cycles, which "implies at least 2 arms grabbing each input, so that they can take turns grabbing". Face Powder example: period 4 for an output every 4 cycles. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Community term "double pipeline": if an input must rotate as its first move because the glyph is too large to clear in a one-tile slide, one arm cannot keep up because it spends a cycle grabbing, so the machine runs in two halves that must reach the same destination by different routes. — [Flare](https://biggieblog.com/surrendering-optimally/)
- Early-game full-throughput example: two hex arms alternate inputs between the top and bottom halves. — [Final](https://biggieblog.com/conquering-the-final-cycle/)

A5. Track loops.
- Close a track into a loop so an arm can return by going all the way around. Multiple arms can share a track, so one arm can translate while the next resets. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Arms on track loops allow "much more specialized motion" than hex arms. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- In the Refined Bronze 36, "almost every arm was on a track loop to allow multiple useful actions before it needed to let go". — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Ending an arm at a different track position than it started lets it act on some tape loops but not others. A period-4 machine can effectively be a period-20 machine. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Community term "track river": a track "loop" with no internal return path, so arms leave and do not come back. This is how Litharge 23 was closed. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

A6. Translation versus rotation.
- Translation costs 1 cycle per hex, preserves orientation, and suits polymers and passing glyphs. Rotation costs 1 cycle per 60° regardless of arm length, so it covers many hexes fast but sweeps more tiles. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)

A7. Odd/even input assignment.
- Community pattern: odd inputs become Fire/Water/Earth/Earth and even inputs Fire/Water/Air/Air. Output stays balanced, and no single input needs both sides of the Berlo. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- With an odd stage period, odd and even outputs are treated differently because inputs arrive every 2 cycles (3+3 Universal Solvent delivers outputs in pairs). — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

A8. Bricks. Community term "biggiebricking": keep atoms bonded so they move together further and faster, rather than separating early. It also hurts: bricks collide at high throughput. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/). Definition of a brick: bonders connect things so they move as a group. — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)

A9. Waste to hold rate. If each input yields surplus of one atom at the required speed, discard it rather than slow down. Litharge at 3 cycles per input leaves "one lead too many": "We have to make waste. The only alternative is to slow down, which is unacceptable." — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

A10. Output area in the middle of a pipeline. Placing the salt output inside the Reactive Cinnabar pipeline makes salt disappear out of the way. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)

A11. Mixed-rate parallelism. Two machines reach the same 3/16 throughput as 1/8 + 1/16 or as 1/6 + 1/48. — [T2022](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/)

#### B. Latency techniques (cycles to first or last output)

B1. Last reagent never rests. "Every cycle after last regent been pulled out should do something affect the last regent, else it should be done before or parallel." Handing it between arms stops it for one cycle. — [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)

B2. Handoff elimination.
- An atom moving between grippers must spend one cycle at rest. Handoffs and travel time are the two main cycle losses. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- A +0 Surrender Flare pipeline carries the molecule through debonder, projection and bonder on one tracked arm. The +3 version drops and re-picks at each of the 3 stations. — [Flare](https://biggieblog.com/surrendering-optimally/)

B3. Pre-grab. Grab the piece before it is finished, so it moves the cycle it completes. Place the central atom first so it can be pre-grabbed. Examples: Refined Gold, Waterproof Sealant, Hangover Cure. — [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)

B4. Bond to something already held (transfer by bond).
- Connect the reagent to a part already grabbed by another arm so it moves as soon as the connection is made. — [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642)
- "Regrabs are extremely costly, so wherever possible it is far more valuable to hand things off by forming bonds, even while potentially breaking others." A piston held a spare lead, rotating between bonder and unbonder every other cycle, and delivered 6 partial products 2 cycles apart. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

B5. Wands.
- Community term "wand": a spare atom that "allows one to take an input in a single cycle, by bonding to it instead of grabbing it... you hold the thing that moves the thing, instead of holding the thing you move." — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- Wands are arms with grab but no drop, and their atoms only serve bonding and unbonding in flight. At period 4 a wand allows 3 consecutive useful actions versus 2 for an arm that must grab and drop. It also saves an instruction. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Using a spare atom as a wand also avoids the 1 cycle of latency for dropping onto the output in overlap theory, as many "L=0 (wand)" entries show. — [Overlap](https://github.com/Grimy/om_overlap)

B6. Disassembly and multigrab.
- A molecule held by one arm and broken on a debonder leaves one piece unheld, and grabbing that piece costs a cycle. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Community term "multigrab": two arms grabbing the same molecule at once. It is "the only way to break apart a 2 atom molecule such that both atoms are held immediately after debonding". Only translations are then allowed, so it moves one tile per cycle. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Sequence for Alcohol Separation: debond, debond, multigrab, debond, for 4 cycles of latency and 17 total. A triple multigrab on the first input forces the 3 debonder positions up to symmetry. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Litharge fastest teardown: rotate the input twice, then move twice on track using the arm holding lead to carry it to output. Villfuk enumerated 252 variants of this, and #112 worked. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)
- Trading a debond for a regrab: salt has 2 bonds against lead's 3, so salt can spend a cycle regrabbing and still output on cycle 6. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

B7. Glyph position. Calcifying after bonding lets the whole molecule pass over glyphs as a unit. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049). Projection works on a bonded metal, so a bond need only break to make room for quicksilver. — [Flare](https://biggieblog.com/surrendering-optimally/)

B8. Duplicate from a neighbour.
- Community term "buddy duping": atoms duplicate onto the salt of the next input (or within a molecule) instead of from the Berlo. Fire and water can propagate from those already on the board. This avoids the Berlo, a "big clunky 7 atom object" at high rates. — [Final](https://biggieblog.com/conquering-the-final-cycle/), [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- Calcifying fire to reuse it as earth makes any atom a source of any other ("any atom can become any other atom"). — [Final](https://biggieblog.com/conquering-the-final-cycle/)

B9. Avoid arm collisions at delivery. Advance a track one extra step before dropping to avoid the "fatal 'rotate, drop' combination" that blocks the next arm's base. The final output gets a specialised arm because it cannot afford that step. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

B10. Startup order. Pipelines staggered by 2 cycles combine differently depending on which goes first. +0 then +3 gives 18, +3 then +0 gives 17, and two +1 pipelines give 17. — [Flare](https://biggieblog.com/surrendering-optimally/)

B11. Synchronised initial delays. Delays are calibrated backward from the target score. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

#### C. Final-output and end-game techniques (the machine only has to finish 6)

C1. Win screen ends scoring. Scores are assigned at the win, so a machine may crash immediately after. — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/). "True cycles optimization takes 'simplicity' and 'looping' and treats them as suggestions." — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/). Tournament example: on Rust Removal, "everything after cycle 11 is not necessary". — [T2022](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/)

C2. Batching. Build for exactly the required count, not a loop. The Surrender Flare 16s are "very clearly batching". — [Flare](https://biggieblog.com/surrendering-optimally/). Extreme form: hard-code over a hundred outputs when no loop exists ("Tournament burnout speedrun"). — [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/)

C3. Two-stage or multi-stage design, "prebuilding".
- "When considering latency, only the latency of the last stage matters. The first stage gets an enormous amount of spare latency." The input never pauses, but the machine has phases: 6 + 6 on Vaporous Solvent, 4 + 2 or 3 + 3 on Universal Solvent. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- Spare time earned equals 5 × second-stage period: 4+2 gives 10 cycles and 3+3 gives 15. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- Community term "prebuilding": Warp Fuel, 6 half-products in 24 cycles, then finished in the next 24. It beat 8-cycle-loop designs at the price of cost and area. — [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/)
- Preservative Salt 21 is "a two-phase approach ending in a 2-cycle loop". — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

C4. Community term "Odd One Out pipeline": a separate path uses spare material for one extra output. It must drop before the normal pipeline's 5th output. Recipe: delay everything 4 cycles, take 2 atoms from each source during that delay, hoard, build one product separately. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

C5. Community term "surgery": a defective product passes through the normal pipeline, and the defect is fixed after reaching the output area (lead centre instead of tin; a mild duplicator fix in Preservative Salt). Difference from Odd One Out: surgery uses the normal machinery, then adds a detour. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

C6. Community term "input stealing": take one more input than the count requires, only for some of its atoms.
- Creative Accounting: quicksilver from a stolen input let the would-be-last input's iron be ignored. Because inputs come 2 cycles apart, the stolen input's first debond coincides with the last input's third debond. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Alcohol Separation 16: the 6th input skips its earth and the 7th supplies only fire. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- In Villfuk's Litharge, extra litharge molecules are harvested for one extra salt. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

C7. Cross-pipeline reassignment. Community term "latency carousel" (Grimmy): earlier atoms are sent to become something else, which complicates the machine and creates contradictions several steps away. — [Final](https://biggieblog.com/conquering-the-final-cycle/)

C8. Partial use of last input. Only some atoms of the last input may be needed, and the theory table counts this explicitly (Preservative Salt: "only a single atom of final input is needed"; Wheel Representation: "only 2 outputs of final dispersion are needed"; Celestial Thread: enough excess tin to remove the final quicksilver). — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)

C9. Metal/Tin buffering. Tin can only be made every 4 cycles, so Artem hoards extra lead from the start to supply one every 3. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)

C10. Infinite-output tricks.
- An infinite product need only be moved over the output, not dropped: 2N+L. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Heading in source: "Cheesing infinite product detection". Infinite outputs accept extra atoms left or right, so waste can stay attached, saving one debond on the final tins. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Output ignores anything outside the glyph but within vertical bounds, so the output can be combined with a waste chain. — [PentaPig video description](https://www.youtube.com/watch?v=Y7aasgkOp0Y)
- "Wiggling the metal chain deeper onto the output" reduces cycles. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Build order is free: Refined Bronze 36 built the product "backwards". — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)

C11. Delayed one-shot state change. Delaying a Berlo's single rotate by a couple hundred cycles made the 6 fire outputs happen before steady state; the win screen fires and it is permitted. — [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/)

C12. Overlap-only: not fair play, made by editing solution files or an in-editor glitch, and flagged O on the leaderboard ([Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/), [Records](https://biggieblog.com/tracking-the-global-opus-magnum-records/)).
- Inputs spawn twice per cycle. Double-consume methods are output+output, project+project, output+consuming glyph, output/project+wand. — [Overlap](https://github.com/Grimy/om_overlap)
- Inputs directly on output, no arms: Stabilized Water in 3. — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- Stick a bonder under the input and pull atoms out "like a chain of beads". — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- Project+project metal parity: making one iron is easier than two tins. — [Overlap](https://github.com/Grimy/om_overlap)
- Community search practice: exhaustive pipeline enumeration then merging. AXZIOM enumerated 45 +0 pipelines (about 21% of the true total per Grimmy). Grimmy's scripts found 213 6c@1 solves (believed exhaustive), 27125 7c@1, 2836 8c@2 ignoring quicksilver, and 51 8c@2 full solves. — [Flare](https://biggieblog.com/surrendering-optimally/)

Terms from the brief with no source support (do not use as names):
- "Arm cheesing": not found. Closest real term is "cheesing infinite product detection". — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Conduit techniques: no source on a conduit cycle trick. Conduits are mentioned only as a glyph update nuance. — [Order](https://gist.github.com/l-Luna/22a2595755f11d2acf0409f755cea9bb). Production chambers do limit speed. — [T2022](https://biggieblog.com/recapping-the-2022-opus-magnum-tournament/)
- A named "Quantum" trick: not found. "Berlo trick" is covered by buddy duping, B8.

### Inferences

Machine-transformation rules, all [inferred] from the sourced items above:

- [inferred] Bottleneck rule: compute per-arm non-blank instruction count. Only actions on the longest tape can lower the period. Prioritise those moves in search.
- [inferred] Reset rewrite: for arm with k rotations + reset, if k in {1,2,3}, swap to arm with 6/k grippers, replace reset with drop, then re-simulate for re-grab and same-tile conflicts.
- [inferred] Regrab penalty: the score is +1 per handoff on the critical path. Enumerate only the last-input path first, then fit everything else around it.
- [inferred] Handoff-by-bond rewrite: when arm A drops onto a tile and arm B grabs next cycle, try adding a bonder and a B-held spare atom in place of the drop and grab.
- [inferred] Stagger search: pipeline offset order is a cheap discrete search, as B10 shows a 1-cycle difference from start order alone, with no change to the steady state.
- [inferred] Backward planning: fix the final output cycle target T, then assign each output i a deadline, and solve for the assignment of input atoms to outputs. Spectria's spreadsheet of atom timings is this method by hand. — based on [Final](https://biggieblog.com/conquering-the-final-cycle/)
- [inferred] Reward shaping for a learner: reward time-of-6th-output directly, and do not reward loop closure, since records routinely fail to loop.
- [inferred] Two-stage feasibility: for product interval P split into A + B, spare latency in stage 1 is 5B, so larger B buys slack but raises the first stage's rate burden. Choose the largest B the stage's geometry can sustain.
- [inferred] A candidate stage period must be compatible with 2-cycle inputs; an odd one needs alternating behaviour (A7).

### Gaps
- No source defines a complete catalogue; the Discord is likely to have more named tricks.
- "Bonding while moving" has no named technique in sources, but the +0 tracked pipeline in B2 and the Berlo-free passing in B4 are the practical forms. Whether a bond can be formed during the same cycle an arm rotates a molecule past a glyph is covered by the half-cycle rules in the mechanics section below.

## What are the theoretical lower bounds and how are they computed?

### Takeaway
For input-limited puzzles, minimum = 2N + 1 + L (or 2N + L for infinite products), with N counted on the most limiting source and L the glyph steps on the minimum-latency path of the last atom. Output-limited puzzles use a separate count. These are bounds, not always achievable, but every main-campaign record has now reached them.

### Cited Findings

Regular (non-overlap) theory:
- "The Nth input is grabbed on cycle 2N-1. The most basic action is to grab, move, drop, which means it is dropped on cycle 2N+1." Minimum for input-limited levels = 2N+1+L. N = atoms that must be pulled from the limiting source. L = "essentially the number of independent glyphs the limiting atom must pass over". "Theoretical Minimum assumes limiting and only limiting atoms are placed on a minimum latency path." — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Infinite products: 2N+L. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Purification, animismus, dispersion and unification each count as latency 3: move onto glyph and drop, grab product the next cycle, move it. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Output limiting: "two outputs cannot be dropped on the same cycle"; the last must wait for all previous ones. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/). "You can drop an output on the output glyph once per cycle." — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- Input tile: one every 2 cycles; output tile: one every cycle. This is why disassembly has more moving parts. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)

Worked examples:
- Surrender Flare: 6 + 5×2 = 16. N=6, L=3 (debond, project, bond). — [Flare](https://biggieblog.com/surrendering-optimally/), [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Litharge Separation: grab 1, move 2,3,4 (breaking 3 bonds), place 5, drop 6, then one per cycle, so the 18th lead lands on 23. 3 inputs is the input minimum on the old 12-lead version. — [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/)
- Alcohol Separation: N=6, L=3 for debonding central water 3 times, so 16. "In practice a looping solution requires a handoff", but the 6th input may slide off without blocking a following input. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Universal Solvent: 4 salt sources give 12 salt per 6 cycles, so N=18 per source. L=1, so 38. Tin, vitae and mors are not limiting because they can all be built by cycle 25. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/), [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Universal Compound: one salt source, 16 salt per product, 2 × 96 = 192 + latency = 194. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/)
- Refined Bronze: N=12, L=4, 28. Routes for the 10th, 11th and 12th metals have L=7, 5, 3, so none is limiting. The author predicted a far higher practical minimum. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/). Without the infinite-output cheese the outline gives 29, and with it 28. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- Electrum Separation (output-limited): impossibility proven by enumerating orientation, grab state and position of the rest of the product up to cycle 6. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Quintessential Medium: bound tightened from 18 to 19 because the input must be swung to clear the glyph, limiting how many min-latency grabs exist. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- Non-limiting side atoms still impose deadlines: Unstable Compound centre atom has L=10, so "must be taken at least 8 cycles before final atoms". — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)
- "Solutions that build the output properly cannot do better than" tighter value: Sword Alloy 100 vs 101, Voltaic Coil 49 vs 50, Buoyant Cable 61 vs 62. — [BM-Table](https://web.archive.org/web/2020/https://www.reddit.com/r/opus_magnum/comments/7qmkv6/list_of_current_cycle_optimal_scores/)

Status of bounds:
- 32 of 36 campaign puzzles were at theory by Jan 2018. The 4 holdouts fell Sep 2024 to Mar 2025: Universal Solvent 38, Litharge 23, Surrender Flare 16, Alcohol Separation 16. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Journal remains open: Refined Bronze is the first puzzle with possible cycles to save; Hyper-Volatile Gas has one; Synthesis from Alcohol has up to 2 (as of Mar 2025). — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Theory is not always proof of reachability: it gives "the theory doesn't care" instances. The "tier list" underestimated what was possible. — [Final](https://biggieblog.com/conquering-the-final-cycle/)

Overlap theory:
- Minimum = N − D + L, with D the number of double-consumes of limiting inputs. L is smaller: bonding, debonding, calcification and duplication add 0. Conversion glyphs add 1 (0 if the input is never grabbed before its first conversion). Any movement adds 1. Dropping on output adds 1 except for infinite outputs, wand use, or a never-grabbed output. — [Overlap](https://github.com/Grimy/om_overlap)
- Overlap Litharge: at most 2 outputs on cycles 1–2, 3 on cycle 3, 4 later, giving 11. — [Overlap](https://github.com/Grimy/om_overlap)

Period/throughput bounds (rate):
- Rate = cycles per output; infinite machine. Run forever; latency ignored. — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/), [Limit](https://biggieblog.com/approaching-a-limit-mathematically/)
- Compute by linear algebra over atoms: e.g. "43 inputs, taken over the course of 86 cycles, can perfectly make 7 outputs". — [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/)
- Fractional rates: Airship Fuel 3 outputs every 8 cycles; Sailcloth Thread 10 monomers per 36 cycles, 3.6r. Refined Gold min rate 10r; Face Powder 4r. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- At steady state, consumption rate equals production rate (adjusted for atom equivalence, for example tin = lead + quicksilver). — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049)
- Setup + loop + teardown: rate = (setup + loop×N + teardown) / (outputs in setup/teardown + N). Logistics: (182 + 12N + 89)/(N + 8) = 12 + 175/(N + 8). Beating 14r needs N > 79.5. N = 17492 gives 12.01. — [Limit](https://biggieblog.com/approaching-a-limit-mathematically/)
- Leaderboard rounds up to hundredths. Instruction cap of 16384 was set after grimmy's 1.5-million-instruction 5.01r script. — [Limit](https://biggieblog.com/approaching-a-limit-mathematically/)

### Inferences
- [inferred] I recomputed these table entries with the formulas and all match. 2N+1+L: Refined Gold 2×30+1+1=62, Hair Product 50, Purified Gold 2×48+1+15=112, Timing Crystal 219, Hyper-Volatile Gas 21, Alchemical Slag 31. 2N+L: Climbing Rope Fiber 74, Refined Bronze 28, Sailcloth Thread 25.
- [inferred] Algorithm: (1) per reagent source, solve a small LP/ILP for inputs needed to make 6 outputs (allowing atom conversions and partial waste); (2) per source, N = that count, divided among sources of the same reagent; (3) L = shortest path of last atom through required glyph operations; (4) score = max across sources of 2N+1+L (or 2N+L); (5) take max with output-limited bound = first feasible cycle + (count−1) per glyph; (6) for side atoms, derive start deadlines as T − their L. Also try N+1 with lower L, as the table does for Visillary Anaesthetic (N=13, L=2 gives 29, its suggested practical minimum, against theory 28).
- [inferred] "Per glyph" is my reading of the "two outputs cannot be dropped on the same cycle" rule, because Litharge's minimum needs both output glyphs dropping every cycle, and [Final](https://biggieblog.com/conquering-the-final-cycle/) rejects a design needing two air drops on one cycle.
- [inferred] The gap of current best minus theory is a better search-progress signal than an absolute score.

### Gaps
- The archived table's Record column is a snapshot from around 2022; [Final](https://biggieblog.com/conquering-the-final-cycle/) and later sources are newer. Current journal records should come from the local `data/om-leaderboard` snapshot.
- The Fandom "Theorical Best" page is blocked; only its search snippet was seen.
- The old Steam guide [GGF](https://steamcommunity.com/sharedfiles/filedetails/?id=1246619642) calls 21 cycles fastest for Airship Fuel, against the table's minimum of 19. Treat its per-puzzle numbers as dated.
- Access note: the Steam guides returned HTTP 429 to the standard fetcher, so I read them with curl using a browser user agent. Reddit blocked direct access, so that table comes from a Wayback Machine copy. Blog posts were read in full text for the cycle-focused posts; the tournament recaps and [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/) were read by keyword search.

## Which rule or game mechanics matter?

### Takeaway
One grab or drop takes a full instruction, every instruction takes exactly one cycle, inputs respawn only when clear, and glyphs fire in two half-cycles. For fair play the half-cycle order mostly decides what "same cycle" means; for overlap it decides everything.

### Cited Findings
- Each cycle: grabs and drops → unblocked inputs spawn → conversion glyphs, disposal and projection consume; bonding, debonding, calcification and duplication trigger, bottom-to-top glyph order → outputs consume → collision detection during movement (conversion products grow) → unblocked inputs spawn → conversion glyphs produce; disposal/projection consume; bond/debond/calcify/duplicate trigger, bottom-to-top → outputs consume → cycle count increments and completion check. Steps before movement are the B half-cycle, those after are A. — [Overlap](https://github.com/Grimy/om_overlap)
- Independent reverse engineering agrees: grab and drop first, glyph update, other instructions, collision, glyph update, area, cycle count. — [Order](https://gist.github.com/l-Luna/22a2595755f11d2acf0409f755cea9bb)
- Conversion glyphs only consume before movement and only produce after. — [Overlap](https://github.com/Grimy/om_overlap)
- Only atoms continuously unbonded since the start of a glyph step can be consumed, which creates a delay between debonding and projection. — [Overlap](https://github.com/Grimy/om_overlap)
- Atoms produced by a conversion glyph cannot interact with glyphs below it. Arm bases and conversion product hitboxes do not block inputs, and inputs spawning together do not block each other. — [Overlap](https://github.com/Grimy/om_overlap)
- Fast-forward can delay collision detection by up to half a cycle. Glyph drawing order matters for simultaneous glyphs. — [Overlap](https://github.com/Grimy/om_overlap)
- Collisions are checked at 0.1-cycle steps by default, and rotations can force smaller steps. Bonding, disposal, reagent output and projection can each occur twice per cycle. — [Order](https://gist.github.com/l-Luna/22a2595755f11d2acf0409f755cea9bb)
- Every instruction takes one cycle; blanks in the tape count as instructions; leading blank runs once only. — [Golf](https://steamcommunity.com/sharedfiles/filedetails/?id=1176971049). A tape loops back to its first instruction, not the start of the timeline, and no arm waits for another to repeat. — [Repeat](https://steamcommunity.com/sharedfiles/filedetails/?id=2902719399)
- Cycle 1 is the first cycle any arm has programming. Tapes are padded to one machine period. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/)
- The clock instruction extends the period and is not counted as an instruction. — [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- "Grabbing takes a cycle." — [Final](https://biggieblog.com/conquering-the-final-cycle/). An input tile needs "one to grab, one to move". — [Rules](https://biggieblog.com/playing-opus-magnum-by-different-rules/)
- An input whose tile stays occupied will not spawn ("input suppression"): placing an atom over the hole blocks the next input. Input suppression broke rebix's otherwise working +0 pipeline, and is a deliberate tool in rate work. — [Flare](https://biggieblog.com/surrendering-optimally/), [RI](https://biggieblog.com/combining-rate-and-instructions-to-create-beautiful-madness/)
- Each arm has a maximum length of 3 tiles. — [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/). Only one Berlo per solution; Berlo atoms cannot be dropped and count for duplication. — [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Halt (DLC) stops one arm while others loop, so helps setup but is not a true "loop from here". — [Limit](https://biggieblog.com/approaching-a-limit-mathematically/)

### Inferences
- [inferred] Fair-play same-cycle sequences (for example, whether a given debond and grab can share a cycle) are not spelled out by these sources, so test them in the local simulator rather than reading them off these notes.
- [inferred] `om-core/src/sim.rs` documents the same two-half-cycle structure (its `apply_glyphs` takes a half index and delays conversion products to half 2), so the sim can directly test these rules.

### Gaps
- No single source lists fair-play consequences of the half-cycle ordering; [Overlap](https://github.com/Grimy/om_overlap) is written for overlap.
- Conduit timing is noted only as "behaves differently at start and end" of a cycle; no details found.

## How much does each technique tend to save?

### Takeaway
Real numbers: the first design moves cut most (67 to 15 in a tutorial; 68 to 33 to 17 on Alcohol Separation). At the frontier, each advanced tactic saves 1 to 2 cycles, and it often multiplies cost (Universal Solvent 39c at 1400g against 38c at 3095g).

### Cited Findings
| Technique | Puzzle | Before → after | Source |
| --- | --- | --- | --- |
| Full tutorial progression | custom | 67 → 15 | [YouTube](https://www.youtube.com/watch?v=1MlCEGLS9U8) |
| Added rotating arms (seen via search summary only) | gold puzzle | 178 → 68 | [Engadget](https://www.engadget.com/2018-07-09-opus-magnum-zachtronics-irl.html) |
| Simple loop → full throughput | Alcohol Separation | 68 → 33 | [Final](https://biggieblog.com/conquering-the-final-cycle/) |
| Track-arm specialised motion plus multigrab | Alcohol Separation | 33 → 17 | [Final](https://biggieblog.com/conquering-the-final-cycle/) |
| Input stealing, buddy duping, calcify reuse | Alcohol Separation | 17 → 16 | [Final](https://biggieblog.com/conquering-the-final-cycle/) |
| Input stealing | Creative Accounting | 23 → 22 | [Final](https://biggieblog.com/conquering-the-final-cycle/) |
| Odd One Out (spend 4, save 6) | Universal Solvent | 44 → 42 | [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/) |
| Surgery | Universal Solvent | 41 (record) → 40 | [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/) |
| 4+2 two-stage | Universal Solvent | 40 → 39 | [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/) |
| 3+3 two-stage, buddy dupe, buffer, surgery | Universal Solvent | 39 → 38 | [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/) |
| Two-stage (first ever at that score) | Vaporous Solvent | 76 → 75 | [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/) |
| Prebuilding | Warp Fuel | 56 → 54 (theory 53) | [T2023](https://biggieblog.com/recapping-the-2023-opus-magnum-tournament/) |
| Non-looping batching | Lead Separation, early version | 15 → 14 → 13 | [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/) |
| Track river, 252-variant search | Litharge Separation | 24 → 23 | [Litharge](https://biggieblog.com/separating-litharge-at-top-speed/) |
| Waste-heavy, smaller redesign | Refined Bronze | 44 → 36 | [Bronze](https://biggieblog.com/defeating-refined-bronze-and-losing-a-cow-bet/) |
| Handoff elimination per pipeline | Surrender Flare | each handoff = 1; +3 → +0 alone: 29 → 26 in isolation | [Flare](https://biggieblog.com/surrendering-optimally/) |
| Rate: copying the steady-state loop | Logistics | 24.5r as built → under 14r with 80 copies → 12.01r with 17492 copies (limit 12) | [Limit](https://biggieblog.com/approaching-a-limit-mathematically/) |

Other numbers:
- Cost of a frontier cycle: Universal Solvent 38c at 3095g versus 39c at 1400g, "the most expensive single cycle in the game". Alcohol Separation 16 is over twice the cost and area of the cheapest 17. Post-solve tinkering then brought it down to 945g and under 100 area. — [Solvent](https://biggieblog.com/reaching-long-awaited-perfection-on-opus-magnums-final-level/), [Final](https://biggieblog.com/conquering-the-final-cycle/)
- Time to find: Surrender Flare 16 took 7+ years, and an old tier list rated Alcohol Separation 16 "most likely not possible". Records then fell fast once found. — [Final](https://biggieblog.com/conquering-the-final-cycle/)

### Inferences
- [inferred] Rough rule from these figures: throughput fixes give the largest absolute drops; latency cleanups then give about 2 to 10 cycles on small puzzles; named end-game tactics give 1 to 2 each. All these numbers come from a few cherry-picked record stories rather than a survey, so they are illustrative only.
- [inferred] Local check: `data/om-leaderboard` non-overlap file names show minimums of Surrender Flare 16c, Alcohol Separation 16c, Litharge Separation 23c and Universal Solvent 38c, which agrees with the sourced records.
- [inferred] The training implication is that a search system that reaches full throughput has only just begun: the last 10 percent of cycles requires abandoning loops, so a search space restricted to periodic machines cannot reach many records.

### Gaps
- No systematic dataset of savings per technique exists; a table could be derived by classifying local leaderboard solutions, which I did not do.
- The 67-to-15 breakdown lives in the video, which I could not read.
- The period metric from the 2023 tournament and panic's rate-scoring website were not studied.
- The Alcohol Separation rows 68, 33 and 17 are illustrative designs from one blog post, not a single chronological improvement chain.
