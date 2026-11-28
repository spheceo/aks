# Real-World YouTube Overlay & Watermark Catalog

Empirical taxonomy of real-world overlays observed across the **Bodycam** ([`dRsquv2F`](https://trello.com/b/dRsquv2F)) and **Interrogation** ([`CJiVnylO`](https://trello.com/b/CJiVnylO/interrogation)) Trello boards, designed to mirror wild YouTube bodycam/interrogation degradations in tonight's self-supervised dual-task inpainter generator (`docs/inpainter.md`).

## 1. Trello Inventory & Channel Sampling Coverage

| Metric | Bodycam Board (`dRsquv2F`) | Interrogation Board (`CJiVnylO`) | Combined Deduplicated |
|---|---:|---:|---:|
| Open cards | 833 | 162 | 995 |
| Cards with YouTube links | 678 | 132 | 810 |
| Unique YouTube URLs | 1962 | 201 | **2131** (1934 live / 197 dead) |
| Distinct live YouTube channels | 433 | 92 | **477** |
| Distinct channels visually inspected (zero full downloads) | 45+ | 18 | **60 distinct channels (>61% of all live board videos)** |

## 2. Archetype Quick-Reference Matrix (for Synthetic Generator)

| ID | Archetype | `aks` Task | Typical Position(s) | Typical Size (% Frame) | Opacity | Key Visual Hazard |
|---|---|---|---|---|---|---|
| `A1` | Translucent Static Mono Wordmarks/Seals | Ghost strip | Bottom/lower-center, top-center, corners | `8–36% W × 2.5–15% H` | `0.12–0.45` | Luma ringing & residual ghosts after analytic unblend |
| `A2` | Colored / Full-Center / Dark-Multiply Watermarks | Dual (hole + ghost) | Dead-center, lower-center | `12–44% W × 8–34% H` | `0.15–0.65` | Severe 4:2:0 red/blue chroma bleed on dark strobes; huge footprint |
| `B` | Moving / Bouncing / Corner-Jumping Logos | Dual (hole + ghost) | Drifts frame-wide or jumps BL↔BR | `8–15% W × 12–20% H` | `0.25–0.65` / `1.0` | Sub-pixel emboss trails; temporal stack can borrow clean BG |
| `C1` | Opaque `CAM N` / `OFFICER N` / Agency Banners | Opaque hole fill | Top-center, top-left, bottom-right | `7–20% W × 3–8% H` | `0.90–1.00` | Drop shadows & bright sky/foliage/ceiling edges |
| `C2` | Opaque Network Corner Bugs & Top Headers | Opaque hole fill | Bottom-left, top-left, full top strip | `8–14% W × 15% H` or `95% × 7%` | `0.90–1.00` | Large solid corner blocks over chairs/zoom cuts + dark radial halo |
| `C3` | Upstream-Watermark Horizontal Blur Bars | Opaque hole fill | Bottom-center border | `45–65% W × 4–7% H` | `1.00` (blur) | Hard seam between sharp scene and frosted smear band |
| `D1` | Speaker-Colored Bold Outlined Subtitles | Opaque hole fill | Bottom-center / lower-third | `25–68% W × 5–14% H` | `1.00` + black stroke | Shaky hands/foliage behind red/cyan/green glyphs + 4:2:0 bleed |
| `D2` | White / Yellow Outlined or Drop-Shadow Subs | Opaque hole fill | Bottom-center, bottom-left (`OFFICER:`) | `28–65% W × 5–12% H` | `1.00` + shadow | Wide soft drop-shadow halos; multi-line dashed dialogue |
| `D3` | Solid Black & Translucent-Box Captions | Dual (hole + ghost) | Bottom-center, bottom-left box, **upper-third** | `22–72% W × 6–16% H` | Box `0.60–0.98`, text `1.0` | Non-bottom placements (top-center & BL corner) on interrogation |
| `D4` | Word-Pop / Active-Highlight / Karaoke Subs | Opaque hole fill | Center / lower-third | `35–68% W × 10–18% H` | `1.00` + thick stroke | Rapid 0.2–0.5s mask geometry jumps & speaker tags/waveforms |
| `E` | **Temporary Animated Like & Subscribe CTAs** | Opaque hole fill | Lower-right, bottom-center, bottom-left | `18–32% W × 8–14% H` | `0.95–1.00` + shadow | 3–8s slide/pop rounded white/red cards + bell/thumb icons + soft shadow |
| `F` | Clean / No-Removal + In-Scene Text Traps | No-op / preserve | Native OSD timestamps + 3D scene text | Varies | N/A | Must NOT erase Axon/Motorola/BL-clock timestamps or `POLICE`/store signs |

## 3. Concrete Training Generator Specifications (Actionable for Tonight)

- **Dual-task batch ratio:** ~`50%` opaque hole-fill masks (`C1/C2/C3/D1/D2/D4/E`), ~`40%` translucent overlays + partially-inverted analytic ghosts (`A1/A2/B/D3-translucent`), ~`10%` zero-mask identity samples (`F` — ensures lossless pass-through outside masks).
- **Mandatory post-composite H.264 4:2:0 encoding (`CRF 20–28`):** Apply real H.264 YUV420p compression *after* compositing synthetic overlays/subtitles onto the 45 clean Drive training clips. Wild channels like `Daily Dose Of Crime`, `ArrestFlix`, and `Midwest Safety` exhibit heavy red/cyan 4:2:0 chroma bleed on dark/strobe backgrounds that clean synthetic composites will miss.
- **Temporal dynamics (5–7 frame stack `t-2..t+2`):** Include all three motion patterns observed in the wild: (1) static masks over shaky camera/hand motion, (2) moving/bouncing watermarks drifting `1–6 px/frame` (`ArrestFlix`, `Dead End Files`), and (3) abrupt mid-stack pop-in/out masks (word-pop captions & 3–8s Like & Subscribe CTA cards).
- **Halo & shadow dilation:** Randomly dilate synthetic binary masks by `1–5 px` beyond crisp glyph/box contours and render soft outer drop shadows (`3–14 px` blur radius) so the model cleans shadows left by `Law&Crime`, `Patrol Stories TV`, and Like/Subscribe cards.

## 4. Detailed Archetype Catalog & Observed Examples

### `A1_translucent_static_mono` — Monochrome Faint–Medium Static Wordmarks & Seals
- **Group:** A. Translucent Static Watermarks · **`aks` Task:** `translucent_ghost_strip` · **Prevalence:** Very High (dominant across Bodycam & Interrogation channels)
- **Positions:** bottom-center (y: 84–95%), center / lower-center (y: 45–80%), top-center (y: 5–14%), top-left / bottom-right corners
- **BBox Size (% frame):** Width `8%–36% of frame`, Height `2.5%–15% of frame`
- **Opacity & Colors:** 0.12–0.45 (sRGB alpha-blend; occasional dark/multiply tint) · Colors: white (#FFFFFF), light-gray (#CCCCCC–#E0E0E0), muted gold/beige seals (#C8B568), dark gray/black multiply (#181818)
- **Stroke / Shadow / Halo:** Usually none or very thin 1px anti-aliased edge; after H.264 4:2:0 CRF 22–28 leaves luma edge ringing and residual ghosting when background shifts
- **Synthetic Generator Note:** CRITICAL — pair with post-composite H.264 4:2:0 (CRF 20–28) + optional residual-ghost hint channel (simulate 5–25% under/over-subtracted analytic un-blend)

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Body Cam Tube** (5) | [Mother Calls 911 for Help on Out of Contro…](https://www.youtube.com/watch?v=7rFFeNHDM2A) | `03:00-10:30` | Bottom-center translucent white 'BODYCAMTUBE' + keyhole/lens icon (~22%W x 5%H, ~25% opacity) crossing moving hands |
| **BodyCamPOV** (12) | [Transgender Woman Goes Ballistic On Office…](https://www.youtube.com/watch?v=tJrq7wYQ81s) | `06:13-21:29` | Lower-center gray sans-serif 'BodyCamPOV' (~16%W x 4%H, ~22% opacity) across night patrol cabin |
| **Crime Time Cam** (24) | [Drunk 20-Year-Old Kicked Out After Taking …](https://www.youtube.com/watch?v=l67mgfP9wnE) | `03:34-12:20` | Wide-spaced lower-center 'CRIME TIME CAM' (~32%W x 4%H, ~20% opacity) over moving crowd |
| **Police Watch** (62) | [Preschool Teacher’s Behavior Toward Toddle…](https://www.youtube.com/watch?v=pPwFDyQyiwI) | `07:50-11:27` | Top-center translucent white 'POLICE WATCH' (~20%W x 5%H, ~25% opacity) over indoor walls |
| **Police Bodycam Station** (9) | [Entitled Government Employee Plays Race Ca…](https://www.youtube.com/watch?v=LA6jmbhXJNk) | `03:03-10:33` | Dead-center large 'POLICE BODYCAM STATION' (~35%W x 5%H, ~18% opacity) |
| **Body Cam Edition** (37) | [When You're Too High to Realize You Ended …](https://www.youtube.com/watch?v=s7b4yJhNr5U) | `05:08-17:44` | Bottom-center 'BODYCAM EDITION' (~15%W x 5%H, ~30% opacity) |
| **Vee Cams** (17) | [Police Rescue 1 Of 8 Kids Left Overnight I…](https://www.youtube.com/watch?v=I-VEpWlp8ok) | `04:02-13:56` | Lower-center stylized white script 'veë' (~8%W x 5%H, ~38% opacity) |
| **The Tell Interrogation** (4) | [Predator Cop Arrested In Front Of His Coll…](https://www.youtube.com/watch?v=LIe3ZdwHf2M) | `25:39-88:38` | Interrogation: faint circular 'CRIME CIRCUS' seal (~14%W x 14%H, ~15% opacity) centered on table |
| **No BS Just Interrogations** (8) | [Mom Discovers Her 17-Year-Old Daughter Is …](https://www.youtube.com/watch?v=PllkE9YGiOI) | `29:19-101:18` | Interrogation: bottom-right translucent gold circular 'NO BS' seal (~9%W x 15%H, ~40% opacity) |
| **Uncovered** (36) | [Woman Attacks Police After Calling For Hel…](https://www.youtube.com/watch?v=kXJffNI-Lgc) | `03:14-11:11` | Top-left faint white 'UNCOVERED' (~14%W x 4%H, ~25% opacity) |
| **NYDETECTIVE** (21) | [Airport Employee Followed 9-Year-Old Into …](https://www.youtube.com/watch?v=DQ4flsOoMPw) | `02:33-08:51` | Bottom-center wide 'NYDETECTIVE' (~40%W x 9%H, ~25% opacity) |

### `A2_translucent_colored_center` — Colored, Full-Center & Mixed-Opacity Emblem Watermarks
- **Group:** A. Translucent Static Watermarks · **`aks` Task:** `dual_hole_and_ghost` · **Prevalence:** High (hardest failure mode for pure-math unblending due to 4:2:0 chroma bleed)
- **Positions:** dead-center (x: 30–70%, y: 35–70%), lower-center (y: 72–90%), bottom-right
- **BBox Size (% frame):** Width `12%–44% of frame`, Height `8%–34% of frame`
- **Opacity & Colors:** 0.15–0.65 (often mixed: ~25% translucent text paired with ~60–90% colored emblem/outline) · Colors: crimson/magenta red (#D9264B), navy/royal blue (#1D3FA6), dark-black multiply (#0A0A0A), red + white stacked, blue/white shields
- **Stroke / Shadow / Halo:** Heavy 4:2:0 chroma subsampling bleed (2x2 pixel U/V halo around red/blue graphics on dark or strobe-lit backgrounds); dark multiply watermarks suppress luma nonlinearly
- **Synthetic Generator Note:** CRITICAL — composite saturated red/blue/magenta & dark-multiply graphics over ultra-dark night/strobe clips BEFORE H.264 4:2:0 encoding so model erases red/blue chroma halos

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Daily Dose Of Crime** (53) | [Evil Woman Orders Pitbull to Attack Ex-Boy…](https://www.youtube.com/watch?v=Dp9HwB2gb98) | `02:24-08:18` | Center-frame stacked magenta-red/white 'daily dose of crime' (~18%W x 12%H, ~38% opacity) over pitch-black night strobes |
| **Unpopular** (119) | [Teen’s Brave Escape from Abusive Dad Ends …](https://www.youtube.com/watch?v=ZttsSVaJSxk) | `04:05-14:08` | Lower-center magenta/white 'UNPOPULAR' badge (~12%W x 10%H, ~45% opacity) — #1 Trello channel (119 vids) |
| **Code Blue Cam** (13) | [Cocky YouTuber Finally Gets What He Deserv…](https://www.youtube.com/watch?v=qzpJZPzgvrA) | `03:06-07:20` | Massive full-center dark-blue 'CODE BLUE CAM' (~42%W x 32%H, ~18% opacity) |
| **Lens Of Law - Police Bodycam Videos** (7) | [Hero Bystander Jumps In as Deranged Man At…](https://www.youtube.com/watch?v=yRpgyk6l66k) | `01:54-06:35` | Large center dark-multiply 'LENS OF LAW' + scales icon (~38%W x 22%H, ~28% opacity) |
| **Blueline Bodycam** (11) | [The Moment Doorbell Cam Proves Woman is Ly…](https://www.youtube.com/watch?v=c_bLV9AGlpg) | `04:40-06:50` | Bottom-right translucent blue/white 'BLUELINE BODYCAM' (~18%W x 8%H, ~25% opacity) |
| **Red Crime Interrogations & Stories** (14) | [Interrogation Of Killer Couple (Cody Denew…](https://www.youtube.com/watch?v=ogKnAmk_zYw) | `06:34-22:43` | Interrogation: upper-center bright red 'RC' monogram (~5%W x 5%H, ~80% opacity) on whiteboard |

### `B_moving_watermark` — Gliding, DVD-Bouncing & Corner-Switching Logos
- **Group:** B. Moving / Bouncing / Corner-Jumping Watermarks · **`aks` Task:** `dual_hole_and_ghost` · **Prevalence:** Medium-High (specifically engineered to defeat static temporal median estimation)
- **Positions:** drifts smoothly across entire frame (x: 8–90%, y: 12–88%), periodic discrete corner jumps (bottom-left <-> bottom-right every 30–120s)
- **BBox Size (% frame):** Width `8%–15% of frame`, Height `12%–20% of frame`
- **Opacity & Colors:** 0.25–0.65 (translucent gliding) or 0.95–1.00 (opaque corner-jumping badges) · Colors: red/magenta handcuffs + white text, gold/yellow circular stamp, purple/red/yellow opaque circular badge
- **Stroke / Shadow / Halo:** Sub-pixel motion interpolation causes bilinear emboss/ringing edges that shift every frame; temporal crop stack (t-2..t+2) can borrow clean background pixels revealed just frames earlier/later!
- **Synthetic Generator Note:** HIGH — animate synthetic watermark position by 1–6 px/frame across 5–7 frame temporal training clips so the temporal network exploits newly exposed clean background pixels without trailing ghosts

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **ArrestFlix** (36) | [Abusive Ex Returns for Revenge, But Cops W…](https://www.youtube.com/watch?v=dKV7tREfb6Q) | `03:16-11:18` | Bouncing red handcuffs + 'ARRESTFLIX' (~9%W x 15%H, ~50% opacity): observed at upper-right (03:16), right-mid (03:24), left-mid (11:18) |
| **Dead End Files** (2) | [Mom Had No Idea Her 12-Year-Old Son Is A W…](https://www.youtube.com/watch?v=gCWHYNHRfQY) | `09:02-09:42` | Interrogation: gliding circular yellow 'DEAD END' logo (~9%W x 15%H, ~30% opacity) crossing static wall & moving suspect (left->center->right->left) |
| **Real Body Cams** (12) | [The Moment Cop Realized He Stopped A Murde…](https://www.youtube.com/watch?v=aSTiRbZY1p8) | `04:38-08:10` | Corner-jumping 100% opaque circular 'REAL BODY CAMS' badge (~8%W x 14%H) switching bottom-left <-> bottom-right |
| **Karen Cam** (14) | [Parents Keep 2y/o Trapped in Closet Behind…](https://www.youtube.com/watch?v=UxAuydwwtbQ) | `03:29-08:14` | Drifting circular translucent 'KAREN CAM' stamp (~14%W x 18%H, ~30% opacity) shifting across lower/mid frame |

### `C1_cam_banner` — Camera / Officer Identifiers (CAM N, OFFICER N, REARSEAT CAM)
- **Group:** C. Opaque Corner / Top Banners, Labels & Channel Bugs · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Very High (standard multi-cam editorial labeling on Bodycam channels)
- **Positions:** top-center (x: 42–58%, y: 2–10%), top-left (x: 2–22%, y: 2–10%), bottom-right (x: 82–97%, y: 86–96%)
- **BBox Size (% frame):** Width `7%–20% of frame`, Height `3%–8% of frame`
- **Opacity & Colors:** 0.90–1.00 (fully opaque fill) · Colors: white bold sans-serif, red-outlined white/dark text, royal blue bold, yellow-filled black-stroked
- **Stroke / Shadow / Halo:** 1–3px black/colored outline or soft dark drop-shadow (3–6px radius); masks must be dilated 2–4px past glyph edge to capture drop-shadow/H.264 halo
- **Synthetic Generator Note:** HIGH — opaque hole-fill over high-frequency sky/foliage/ceiling/patrol-car textures with 2–4px halo dilation

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **ArrestFlix** (36) | [Abusive Ex Returns for Revenge, But Cops W…](https://www.youtube.com/watch?v=dKV7tREfb6Q) | `03:16-11:18` | Top-center opaque red-outlined 'CAM 1 / CAM 2 / CAM 3' (~8%W x 4%H) |
| **Body Cam Watch** (6) | [When the Suspects Try to Take Over the Inv…](https://www.youtube.com/watch?v=zM-Bs_Cdsfc) | `09:12-31:47` | Top-center opaque blue 'CAM 1 / CAM 4 / CAM 7' + 'BODY CAM WATCH' sub-label (~10%W x 7%H) |
| **Patrol Stories TV** (8) | [Man's Tough Guy Act With Police Backfired](https://www.youtube.com/watch?v=67r4Eadt2P4) | `03:37-12:30` | Top-center white 'OFFICER 1' & top-left 'REARSEAT CAM' (~14%W x 5%H, 100% opaque) |
| **Vee Cams** (17) | [Police Rescue 1 Of 8 Kids Left Overnight I…](https://www.youtube.com/watch?v=I-VEpWlp8ok) | `04:02-13:56` | Bottom-right opaque yellow/black-outlined 'Officer 1 / Officer 2' (~14%W x 7%H) |
| **Code Blue Cam** (13) | [Cocky YouTuber Finally Gets What He Deserv…](https://www.youtube.com/watch?v=qzpJZPzgvrA) | `03:06-07:20` | Top-left white drop-shadow 'Officer Volquez-Ozuna / Officer Stenbeck' (~16%W x 3.5%H) |
| **Crime Explorer** (10) | [Evil Teen Realizes Cops Found Their Distur…](https://www.youtube.com/watch?v=MX_MbnP2XZ0) | `08:46-29:52` | Top-left white 'ACTUAL BODYCAM FOOTAGE' / 'JOHN FUENTES INTERROGATION' (~18%W x 3.5%H) |
| **The Cop Cam** (7) | [Girl Gets Busted With $1,750,000 Worth of …](https://www.youtube.com/watch?v=Zw1o7tx_vIA) | `02:36-09:00` | Top-left white outlined 'Ohio State Highway Patrol' (~14%W x 3%H) |

### `C2_channel_bug_header` — Opaque Network Corner Bugs, Pills & Full-Width Top Headers
- **Group:** C. Opaque Corner / Top Banners, Labels & Channel Bugs · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** High (especially Law&Crime Network/BodyCam & Interrogation channels)
- **Positions:** bottom-left (x: 2–16%, y: 78–96%), top-left (x: 2–14%, y: 2–14%), full top strip (x: 2–98%, y: 0–8%)
- **BBox Size (% frame):** Width `8%–14% (corner bug) or 35%–96% (header banner)`, Height `4%–17% of frame`
- **Opacity & Colors:** 0.90–1.00 (opaque white/colored graphics, sometimes over a dark vignette/gradient) · Colors: white + red accents (Law&Crime), white/gray circular pills, dark serif text over light wall / white text over pillarbox, red 'LIVE' pill
- **Stroke / Shadow / Halo:** Strong radial dark drop-shadow behind white broadcast bugs (Law&Crime); rectangular header bars sit flush against top frame border
- **Synthetic Generator Note:** HIGH — include large opaque corner blocks (up to ~14%W x 16%H) overlapping edges, chair legs, and camera zoom cuts

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Law&Crime Network** (115) | [46-Year-Old Teacher’s Sexual Relationship …](https://www.youtube.com/watch?v=mxLpOHlFsyE) | `18:09-27:00` | Bottom-left opaque 'LAW&CRIME / ON THE CASE' (~12%W x 16%H) with dark radial drop-shadow over interrogation room |
| **Law&Crime BodyCam** (57) | [Cops Walk Into Disturbing Crime Scene](https://www.youtube.com/watch?v=T17jxk25I8w) | `06:06-21:04` | Bottom-left opaque bracketed white/red 'LAW&CRIME BODY CAM' (~8%W x 15%H) across both bodycam & interrogation |
| **Red Crime Interrogations & Stories** (14) | [Interrogation Of Killer Couple (Cody Denew…](https://www.youtube.com/watch?v=ogKnAmk_zYw) | `06:34-22:43` | Interrogation: full top-edge serif banner 'Red Crime Interrogations & Stories' (~95%W x 7%H) |
| **Red Circle Interrogations and Confessions** (4) | [⭕Brandon Daniel - Cop Killer - Police Inte…](https://www.youtube.com/watch?v=D3esSfPSKIs) | `28:08-97:13` | Interrogation: top-left red 'LIVE' box + top-right white 'Red Circle Interrogations and Confessions' header (~36%W x 4%H) |
| **The CrimePiece** (17) | [Jail Guard Caught Bringing Drugs into Jail…](https://www.youtube.com/watch?v=Z0zYw7HL2Rc) | `03:17-03:25` | Top-left opaque circular gray/white 'THE CRIMEPIECE' badge (~9%W x 10%H) |
| **BodyCam Pro** (9) | [Shoplifter’s “Foil” Proof Plan Fails Insta…](https://www.youtube.com/watch?v=l4ZDKptUPrw) | `10:19` | Top-left opaque white pill 'BodyCamPro' (~10%W x 4%H) |
| **PoliceActivity** (81) | [San Diego Cop Locks Himself in Backseat Wi…](https://www.youtube.com/watch?v=w8iBVHyWj0k) | `00:05-01:30` | Bottom-left opaque white/blue 'POLICE ACTIVITY' bug (~12%W x 8%H) |

### `C3_blur_redaction_bar` — Upstream-Watermark Blur Bars / Redaction Strips
- **Group:** C. Opaque Corner / Top Banners, Labels & Channel Bugs · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Low-Medium (seen on repackaged channels covering an upstream channel's bottom watermark)
- **Positions:** bottom-center edge (x: 15–85%, y: 92–99%)
- **BBox Size (% frame):** Width `45%–65% of frame`, Height `4%–7% of frame`
- **Opacity & Colors:** 1.00 (Gaussian-blurred / frosted horizontal bar) · Colors: blurred average of underlying pixels (grayish-neutral band)
- **Stroke / Shadow / Halo:** Hard rectangular edge separating sharp scene from smeared bar
- **Synthetic Generator Note:** LOW-MEDIUM — naturally covered by wide bottom-band opaque hole-fill masks

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Real Body Cams** (12) | [The Moment Cop Realized He Stopped A Murde…](https://www.youtube.com/watch?v=aSTiRbZY1p8) | `07:45-08:10` | Bottom-center horizontal Gaussian blur bar (~60%W x 6%H) masking upstream watermark beneath 'Real Body Cams' |

### `D1_colored_outlined_subs` — Speaker-Color-Coded Bold Outlined Captions (No Box)
- **Group:** D. Burned-In Subtitles & Captions · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Very High (#1 subtitle style on modern Bodycam YouTube channels)
- **Positions:** bottom-center (y: 80–94%), lower-third (y: 74–88%)
- **BBox Size (% frame):** Width `25%–68% of frame`, Height `5%–14% of frame (1–2 lines; up to 16% for bilingual 2-line)`
- **Opacity & Colors:** 1.00 fill + 1.00 thick black outline + 0.4–0.8 drop shadow · Colors: cyan/sky-blue (officer), bright red/coral (suspect), lime/neon green, magenta/pink, yellow, white
- **Stroke / Shadow / Halo:** Heavy 2–5px solid black stroke + outer glow/shadow + strong H.264 4:2:0 color bleed around saturated red/cyan glyphs; text mask dilated 3–5px
- **Synthetic Generator Note:** CRITICAL — primary reason the neural inpainter exists! Must handle rapid shaky motion & moving hands right behind dense colored glyph masks without Criminisi boiling

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Midwest Safety** (23) | [He Tried Arresting a Police Officer](https://www.youtube.com/watch?v=E7tggzRfrI8) | `02:55-10:05` | Cyan (officer) vs red (suspect) thick black-outlined bold captions (~35–65%W x 6–11%H) |
| **CK Bodycam** (12) | [Toxic Girlfriend Caught Beating Boyfriend …](https://www.youtube.com/watch?v=fF8Rf9gzjI8) | `06:14-21:34` | Green vs red speaker-coded thick-outlined captions (~30–60%W x 6%H) |
| **Uncovered** (36) | [Woman Attacks Police After Calling For Hel…](https://www.youtube.com/watch?v=kXJffNI-Lgc) | `03:14-11:11` | Magenta vs blue vs red bold outlined captions (~25–45%W x 6%H) |
| **ArrestFlix** (36) | [Abusive Ex Returns for Revenge, But Cops W…](https://www.youtube.com/watch?v=dKV7tREfb6Q) | `03:16-11:18` | Green/gray/orange outlined captions + '[Over Comms]' 2-line tag (~30–55%W x 7–10%H) |
| **Karen Cam** (14) | [Parents Keep 2y/o Trapped in Closet Behind…](https://www.youtube.com/watch?v=UxAuydwwtbQ) | `03:29-03:37` | Large heavy-stroke 2-line cyan/white captions (~55%W x 14%H) |
| **Cops & Karens** (7) | [Illegal Immigrant Shoplifting Sisters Real…](https://www.youtube.com/watch?v=OfKnxYSPs5s) | `02:51-06:44` | Bilingual 2-line captions (small red/cyan Spanish over bold white English, ~30–50%W x 10%H) |
| **Lens Of Law - Police Bodycam Videos** (7) | [Hero Bystander Jumps In as Deranged Man At…](https://www.youtube.com/watch?v=yRpgyk6l66k) | `01:54-06:35` | Bright red / teal bold outlined captions over snow & bodycam motion |

### `D2_white_yellow_outlined_subs` — Classic White / Yellow Outlined or Drop-Shadow Captions (No Box)
- **Group:** D. Burned-In Subtitles & Captions · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Very High (classic documentary / broadcast / interrogation captions)
- **Positions:** bottom-center (y: 82–94%), bottom-left aligned (x: 4–42%, y: 84–94%, e.g. Beyond Evil 'OFFICER:')
- **BBox Size (% frame):** Width `28%–65% of frame`, Height `5%–12% of frame (1–2 lines)`
- **Opacity & Colors:** 1.00 fill + 0.6–1.0 black stroke/shadow · Colors: pure white (#FFFFFF), broadcast yellow (#FFE033 / #F5D742), lavender-white with purple glow, blue speaker header + white text
- **Stroke / Shadow / Halo:** 1.5–3px black outline OR soft 4–8px feathered drop shadow (leaves gray halo if mask is too tight)
- **Synthetic Generator Note:** HIGH — vary tight glyph-contour masks vs slightly inflated bounding-band masks so model handles both mask styles cleanly

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Police Watch** (62) | [Preschool Teacher’s Behavior Toward Toddle…](https://www.youtube.com/watch?v=pPwFDyQyiwI) | `03:19-07:50` | Bold yellow 2-line or lavender-glow outlined captions (~45–65%W x 7–12%H) |
| **Daily Dose Of Crime** (53) | [Evil Woman Orders Pitbull to Attack Ex-Boy…](https://www.youtube.com/watch?v=Dp9HwB2gb98) | `02:24-08:18` | Crisp small white thin-outlined captions over ultra-dark night footage (~30–55%W x 5%H) |
| **Patrol Stories TV** (8) | [Man's Tough Guy Act With Police Backfired](https://www.youtube.com/watch?v=67r4Eadt2P4) | `03:37-03:45` | Multi-line dashed white dialogue with soft drop shadow (~40%W x 9%H) |
| **Beyond Evil** (16) | [Mom Discovers Her Teen Son Just Killed Som…](https://www.youtube.com/watch?v=HnQjlRhfdy0) | `05:49-13:46` | Bottom-left aligned blue 'OFFICER:' header + white drop-shadow text (~35%W x 8%H) |
| **Red Thread Interrogations** (20) | [Wife Orders Hitman To Kill Her Husband - H…](https://www.youtube.com/watch?v=KFnT0ANNRfU) | `07:02-23:50` | Interrogation: crisp 2-line white black-outlined captions (~45–60%W x 8–11%H) |
| **Law&Crime BodyCam** (57) | [Cops Walk Into Disturbing Crime Scene](https://www.youtube.com/watch?v=T17jxk25I8w) | `14:25` | Interrogation: classic broadcast yellow black-stroked captions (~35%W x 5%H) |

### `D3_boxed_captions` — Solid Black & Translucent-Box Captions (Bottom, Corner & Top)
- **Group:** D. Burned-In Subtitles & Captions · **`aks` Task:** `dual_hole_and_ghost` · **Prevalence:** Very High on Interrogation channels; Medium on Bodycam channels
- **Positions:** bottom-center (y: 82–95%), bottom-left corner box (x: 2–26%, y: 74–92%), upper-third / top-center (y: 8–18%, e.g. Sam's Interrogations!)
- **BBox Size (% frame):** Width `22%–72% of frame`, Height `6%–16% of frame`
- **Opacity & Colors:** Box: 0.60–0.98 dark/black (#000000); Text: 1.00 white, yellow, or cyan · Colors: black box + white text, black box + cyan/teal text, translucent dark box + yellow text
- **Stroke / Shadow / Halo:** Sharp rectangular or slightly rounded-corner box boundary; when translucent (60–80%), underlying wall/table/clothes remain faintly visible (dual-task helps enormously!)
- **Synthetic Generator Note:** CRITICAL — include BOTH 100% opaque black boxes (pure hole fill) AND 60–85% translucent dark boxes (residual-signal recovery) at bottom, bottom-left, AND top-center!

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Dead End Files** (2) | [Mom Had No Idea Her 12-Year-Old Son Is A W…](https://www.youtube.com/watch?v=gCWHYNHRfQY) | `09:02-31:36` | Interrogation: solid black bottom-center rounded bar + crisp white 1–2 line text (~45–70%W x 7–11%H) |
| **Red Crime Interrogations & Stories** (14) | [Interrogation Of Killer Couple (Cody Denew…](https://www.youtube.com/watch?v=ogKnAmk_zYw) | `06:34-22:43` | Interrogation: bottom-left solid black square/rect box (~24%W x 16%H, 2–3 wrapped lines) |
| **Sam's Interrogations** (9) | [18-Year-Old Shoots Ex And Love Rival - Doe…](https://www.youtube.com/watch?v=qCZDsaTH81w) | `04:48-16:37` | Interrogation: UPPER-THIRD translucent dark box with yellow/cyan text (~38–50%W x 6%H) |
| **Behind Detective's Mind** (3) | [“Friendly” Cop Has No Idea AirTag Exposed …](https://www.youtube.com/watch?v=ewCKwhXUK2A) | `24:54-36:24` | Interrogation: solid black bottom bar with bright cyan/teal text (~30–40%W x 7%H) |
| **Interrogators Playbook** (8) | [THE MOMENT AVA KNEW IT WAS OVER](https://www.youtube.com/watch?v=J8w_KM4VXbg) | `05:08-12:08` | Interrogation: translucent dark bar (~75% opacity) + white text (~35%W x 6%H) |
| **Inspector Ted** (10) | [Evil Wife Tries To Frame Husband, Not Real…](https://www.youtube.com/watch?v=649TcIBMrOQ) | `04:14-10:00` | Bodycam: translucent dark box + yellow text (~40%W x 6%H) |

### `D4_word_pop_karaoke_subs` — Word-Pop / Active-Highlight / Speaker-Tag Captions
- **Group:** D. Burned-In Subtitles & Captions · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Medium (fast-growing Shorts/TikTok-influenced true-crime editing style)
- **Positions:** center / lower-third (y: 45–88%)
- **BBox Size (% frame):** Width `35%–68% of frame`, Height `10%–18% of frame`
- **Opacity & Colors:** 1.00 fill + heavy 3–6px black stroke + bold drop shadow · Colors: bright yellow/green/cyan active words, white inactive words, colored small speaker pill/tag above ('OFFICER', 'SUSPECT')
- **Stroke / Shadow / Halo:** Oversized condensed bold fonts; rapid word-by-word pop/scale changes every 0.2–0.5s; occasionally paired with animated white audio waveform bars
- **Synthetic Generator Note:** MEDIUM-HIGH — randomize mask shape frame-to-frame inside temporal sequences (simulating fast caption/word pops) so the temporal stack stays stable when mask geometry changes abruptly

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Bodycam Detective** (7) | [When On-Duty Cops Catch Their Wives Cheati…](https://www.youtube.com/watch?v=1d3mmvf6Xi0) | `00:10-01:20 & 12:16` | Oversized green/yellow/blue word-pop captions + speaker tags ('OFFICER', 'GOOD COP', 'BIMBO') (~40–65%W x 10–15%H) |
| **Blueline Bodycam** (11) | [The Moment Doorbell Cam Proves Woman is Ly…](https://www.youtube.com/watch?v=c_bLV9AGlpg) | `01:58-02:06` | Animated white audio waveform bars + centered white pop captions (~50%W x 12%H) |

### `E_like_subscribe_cta` — Transient Like / Subscribe / Bell Pop-Up Cards & Pills (3–8s)
- **Group:** E. Temporary Animated Like & Subscribe Pop-Ups / CTA Cards · **`aks` Task:** `opaque_hole_fill` · **Prevalence:** Medium (intermittent 3–8s bursts in intro 0:15–1:30, mid-roll 4:00–8:00, or outro; easy to miss in sparse sampling)
- **Positions:** lower-right (x: 62–95%, y: 74–94%), bottom-center (x: 34–66%, y: 76–94%), bottom-left (x: 4–34%, y: 76–94%)
- **BBox Size (% frame):** Width `18%–32% of frame`, Height `8%–14% of frame (aspect ~2.2:1 to 3.4:1)`
- **Opacity & Colors:** 0.95–1.00 opaque card/pill + 0.25–0.45 wide soft drop shadow · Colors: white/light-gray rounded card (#F8F8F8) or dark charcoal card (#1E1E1E), YouTube red (#FF0000 / #CC0000) 'SUBSCRIBE' pill button, blue/white thumbs-up + yellow/gray bell icons + white/black pointer cursor
- **Stroke / Shadow / Halo:** Rounded rectangle corners (r = 12–24px) with broad 8–16px soft dark drop shadow; slides up or scales in/out over 0.3–0.5s (creating semi-transparent/motion-blurred boundary frames during entry/exit)
- **Synthetic Generator Note:** HIGH — add transient 18–32%W x 8–14%H rounded-rect opaque masks with soft dark outer drop-shadow halos and 3–8s slide-in/out appearance inside temporal training clips

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Real Body Cams** (12) | [The Moment Cop Realized He Stopped A Murde…](https://www.youtube.com/watch?v=aSTiRbZY1p8) | `07:12-07:20` | Mid-roll animated white/red rounded 'SUBSCRIBE' pill + bell/cursor CTA card popping up in lower-right (~22%W x 10%H, ~5–7s duration) |
| **No BS Just Interrogations** (8) | [Mom Discovers Her 17-Year-Old Daughter Is …](https://www.youtube.com/watch?v=PllkE9YGiOI) | `00:10-00:25` | Intro gold membership/subscribe CTA graphic ('JOIN FOR ONLY 1.99 / THANK YOU') over dark intro |
| **Crime Time Cam** (24) | [Drunk 20-Year-Old Kicked Out After Taking …](https://www.youtube.com/watch?v=l67mgfP9wnE) | `15:55-16:10` | Outro 'THANKS FOR WATCHING AND REMEMBER TO LIKE / AND SUBSCRIBE' bottom CTA text banners |

### `F_clean_negative_control` — Native Timestamps Only + Real-World In-Scene Text (POLICE / Retail Signs)
- **Group:** F. Clean / No-Removal Footage & In-Scene Text Traps · **`aks` Task:** `no_op_preserve` · **Prevalence:** Medium (~15–20% of Trello links are clean raw FOIA uploads or clean channels with zero overlays)
- **Positions:** native timestamps: top-right (Axon), top-strip (Motorola), bottom-left (vintage interrogation clock), top-center (some fleet cams), real-world scene text anywhere in frame
- **BBox Size (% frame):** Width `varies`, Height `varies`
- **Opacity & Colors:** N/A — MUST NOT BE REMOVED · Colors: Axon yellow/white + yellow triangle, Motorola white top bar, interrogation white clock ('04/09/2017 11:44:35'), in-scene POLICE/SHERIFF vests, cruiser lettering, store signage
- **Stroke / Shadow / Halo:** N/A
- **Synthetic Generator Note:** EVALUATION ONLY (for detection false-positive testing) + 5–10% zero-mask identity training samples (mask = 0 -> output == input) so the inpainter is a lossless pass-through outside masks

| Channel (Board Count) | Example YouTube Link | Sample Time | Visual Observation |
|---|---|---|---|
| **Police Release** (29) | [Police Surprise Jealous Ex After She Destr…](https://www.youtube.com/watch?v=C7qAAvNIr0Q) | `02:35-09:30` | Clean 1080p Axon Body 3 (Police Release): native top-right timestamp + officer uniforms only |
| **AMatterOfCrime** (17) | [Mother Arrested for Forcing 5-Year-Old to …](https://www.youtube.com/watch?v=iqHIy4iJOPI) | `03:10-11:30` | Clean 4K Motorola BWC inside Walmart (AMatterOfCrime): native top-strip + bright 'Walmart+' signage & shirt text |
| **Interrogation Archive** (5) | [Ashely Hoath Interrogation | 18 Year Old E…](https://www.youtube.com/watch?v=bE5kv4iRfRI) | `18:15-63:30` | Clean 320x240 Interrogation (Interrogation Archive): native bottom-left clock '04/09/2017 11:44:35' only |
| **Couch Detectives - Crime Psychology** (6) | [17 Year Old MURDERS 33 Year Old Boyfriend'…](https://www.youtube.com/watch?v=w5j6VcaVqBw) | `22:00-76:30` | Clean 1080p static interrogation room (Couch Detectives): zero timestamps, zero watermarks, zero subs |
| **The Crime Seen** (10) | [Killer Law Enforcement Officer Realizes Hi…](https://www.youtube.com/watch?v=novlhbWSvUE) | `29:50-103:20` | Clean 1080p B&W IR interrogation room (The Crime Seen): zero overlays |
| **Bodycam Files** (8) | [19yo Gets A Reality Check After Fighting E…](https://www.youtube.com/watch?v=2uoQLbEbtWk) | `02:35-09:15` | Clean 1080p Axon Body 3 (Bodycam Files): officer vests & cruisers only |
| **Real World Police** (10) | [Police Officer Arrests Her Supervisor](https://www.youtube.com/watch?v=NdtBfQsUXnE) | `10:10-35:25` | Clean 1080p night Axon Body 3 (Real World Police): zero overlays |
