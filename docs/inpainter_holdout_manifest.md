# Patch Inpainter Blind Holdout Test Set Manifest

**Total Blind Evaluation Clips:** **16 YouTube clips** from **16 distinct channels** · **12.25 min (735s)** of tight 45–60s target windows  
**Zero Training Leakage:** 0/16 overlap with the 45 clean Drive training clips in [inpainter_dataset_manifest.md](inpainter_dataset_manifest.md)  
**Companion Catalog:** Overlay archetype definitions (`A1`–`F`) are documented in [inpainter_overlay_catalog.md](inpainter_overlay_catalog.md).

## Evaluation Balance Scorecard

| Slice | Clips | Duration | Purpose |
|---|---:|---:|---|
| **Bodycam / Dashcam / Backseat Overlays** | 9 | 7.00 m (420s) | Moving/static translucent watermarks (`ArrestFlix`, `Body Cam Tube`, `Unpopular`, `Code Blue Cam`, `Daily Dose`), animated Like & Subscribe CTA (`Real Body Cams`), `OFFICER 1`/`CAM 3` banners, speaker-colored & word-pop subs |
| **Interrogation Overlays** | 4 | 3.00 m (180s) | Bouncing logo + black bar (`Dead End Files`), top header + red `RC` + BL box (`Red Crime`), opaque corner bug (`Law&Crime`), upper-third dark box (`Sam's Interrogations`) |
| **Clean Negative Controls (No-Removal)** | 3 | 2.25 m (135s) | 2 Bodycam (clean Axon + Motorola inside Walmart with retail signage) + 1 Interrogation (vintage 240p with native bottom-left clock) — tests false positives |
| **Total Blind YouTube Holdout** | **16** | **12.25 m (735s)** | **16 distinct channels · 100% archetype coverage · 0 training overlap** |

## 1. Bodycam, Dashcam & Backseat Overlay Holdouts (9 Clips)

| ID | Channel | YouTube Clip | Target Window | Res | Archetypes | Native OSD | What This Tests |
|---|---|---|---|---|---|---|---|
| `HOLD-01` | **ArrestFlix** | [Abusive Ex Returns for Revenge, But …](https://www.youtube.com/watch?v=dKV7tREfb6Q) | `03:10-03:55` (45s) | `1920x1080` | `B`, `C1`, `D1` | top-right (Axon Body 3) | Gliding/bouncing translucent red handcuffs + ARRESTFLIX watermark, top-center red-outlined CAM 3 banner, and speaker-colored outlined subs ([Over Comms] / green / gray) over daylight moving scene. |
| `HOLD-02` | **Body Cam Tube** | [Mother Calls 911 for Help on Out of …](https://www.youtube.com/watch?v=7rFFeNHDM2A) | `09:55-10:40` (45s) | `1920x1080` | `A1` | top-right (Axon Body 4) | Static translucent monochrome BODYCAMTUBE wordmark + lens icon (~22%W x 5%H, ~25% opacity) directly across close-up moving hands holding phone & indoor hallway. |
| `HOLD-03` | **Real Body Cams** | [The Moment Cop Realized He Stopped A…](https://www.youtube.com/watch?v=aSTiRbZY1p8) | `07:05-08:05` (60s) | `3840x2160` | `E`, `B`, `A1`, `C3`, `D1` | top-center (white timestamp) | Temporary animated red/white SUBSCRIBE CTA pop-up card (~07:12-07:20 lower-right), corner-jumping opaque REAL BODY CAMS badge, bottom horizontal blur bar + translucent wordmark, and yellow/cyan subs. |
| `HOLD-04` | **Daily Dose Of Crime** | [Evil Woman Orders Pitbull to Attack …](https://www.youtube.com/watch?v=Dp9HwB2gb98) | `02:15-03:00` (45s) | `1920x1080` | `A2`, `D2` | top-right (Axon Body 4) | 4:2:0 chroma-bleed stress test: center-frame translucent magenta-red/white 'daily dose of crime' stacked watermark + bottom white outlined subs over pitch-black night scene with blue/red strobes. |
| `HOLD-05` | **Unpopular** | [Teen’s Brave Escape from Abusive Dad…](https://www.youtube.com/watch?v=ZttsSVaJSxk) | `03:55-04:40` (45s) | `1920x1080` | `A2` | top-right (Axon Body 3) | #1 Trello channel (119 vids): lower-center magenta/white translucent UNPOPULAR badge (~45% opacity) occluded by fast-moving hands/sunglasses in bright daylight car doorway. |
| `HOLD-06` | **Code Blue Cam** | [Cocky YouTuber Finally Gets What He …](https://www.youtube.com/watch?v=qzpJZPzgvrA) | `03:00-03:45` (45s) | `1920x1080` | `A2`, `C1`, `D1` | top-right (Axon Body 4) | Huge full-center translucent dark-blue CODE BLUE CAM (~42%W x 32%H), top-left white 'Officer Volquez-Ozuna' label, and dark-red outlined bottom subs over night arrest. |
| `HOLD-07` | **Patrol Stories TV** | [Man's Tough Guy Act With Police Back…](https://www.youtube.com/watch?v=67r4Eadt2P4) | `03:30-04:15` (45s) | `1920x1080` | `C1`, `D2` | top-strip (Motorola Solutions) | Opaque top-center 'OFFICER 1' banner + multi-line dashed white drop-shadow dialogue over night traffic stop (bonus: REARSEAT CAM IR segment at 08:30-09:15 in same video). |
| `HOLD-08` | **Midwest Safety** | [He Tried Arresting a Police Officer](https://www.youtube.com/watch?v=E7tggzRfrI8) | `02:45-03:30` (45s) | `1920x1080` | `D1` | top-right (small non-Axon) | Speaker-colored cyan vs red thick-outlined bold captions over shaky daylight walking, close-up subject, and real-world patrol vehicle lettering. |
| `HOLD-09` | **Bodycam Detective** | [When On-Duty Cops Catch Their Wives …](https://www.youtube.com/watch?v=1d3mmvf6Xi0) | `12:05-12:50` (45s) | `1920x1080` | `D4` | none (cropped) | Bold TikTok/word-pop & speaker-label captions ('BIMBO / Like, I'm pretty sure...') directly adjacent to real-world 'POLICE' cruiser decals at night. |

## 2. Interrogation Overlay Holdouts (4 Clips)

| ID | Channel | YouTube Clip | Target Window | Res | Archetypes | Native OSD | What This Tests |
|---|---|---|---|---|---|---|---|
| `HOLD-10` | **Dead End Files** | [Mom Had No Idea Her 12-Year-Old Son …](https://www.youtube.com/watch?v=gCWHYNHRfQY) | `09:00-09:45` (45s) | `1920x1080` | `B`, `D3` | none | Interrogation dual-stress: gliding/bouncing translucent circular yellow DEAD END logo crossing static wall & moving suspect + opaque solid black-bar white captions at bottom. |
| `HOLD-11` | **Red Crime Interrogations & Stories** | [Interrogation Of Killer Couple (Cody…](https://www.youtube.com/watch?v=ogKnAmk_zYw) | `06:25-07:10` (45s) | `1920x1080` | `C2`, `A2`, `D3` | none | #2 Interrogation channel: full top-edge channel header banner, bright red center 'RC' monogram on whiteboard, and non-standard bottom-left opaque black square caption box. |
| `HOLD-12` | **Law&Crime Network** | [46-Year-Old Teacher’s Sexual Relatio…](https://www.youtube.com/watch?v=mxLpOHlFsyE) | `26:15-27:00` (45s) | `1920x1080` | `C2` | none | #1 Interrogation / #2 Bodycam network (115 vids): large 100% opaque bottom-left 'LAW&CRIME ON THE CASE' corner bug with dark radial shadow across camera zoom cuts & chair. |
| `HOLD-13` | **Sam's Interrogations** | [18-Year-Old Shoots Ex And Love Rival…](https://www.youtube.com/watch?v=qCZDsaTH81w) | `04:40-05:25` (45s) | `1920x1080` | `D3` | none | #3 Interrogation channel: translucent dark-box yellow/cyan captions placed in the UPPER THIRD (not bottom), verifying position-agnostic interrogation caption removal. |

## 3. Clean "No-Removal" Negative Controls (3 Clips: 2 Bodycam + 1 Interrogation)

| ID | Channel | YouTube Clip | Target Window | Res | Archetypes | Native OSD | What This Tests |
|---|---|---|---|---|---|---|---|
| `HOLD-14` | **Police Release** | [Police Surprise Jealous Ex After She…](https://www.youtube.com/watch?v=C7qAAvNIr0Q) | `02:35-03:20` (45s) | `1920x1080` | `F` | top-right (Axon Body 3) | NEGATIVE CONTROL (Bodycam): 100% clean Axon Body 3 indoor/outdoor footage with native top-right timestamp & uniforms only. Zero false-positive removals allowed. |
| `HOLD-15` | **AMatterOfCrime** | [Mother Arrested for Forcing 5-Year-O…](https://www.youtube.com/watch?v=iqHIy4iJOPI) | `03:10-03:55` (45s) | `3840x2160` | `F` | top-strip (Motorola Solutions) | NEGATIVE CONTROL (In-Scene Text Stress Test): clean 4K Motorola BWC inside Walmart with prominent retail signage ('Walmart+') & printed shirts. Must preserve all scene text & top-strip OSD. |
| `HOLD-16` | **Interrogation Archive** | [Ashely Hoath Interrogation | 18 Year…](https://www.youtube.com/watch?v=bE5kv4iRfRI) | `18:15-19:00` (45s) | `320x240` | `F` | bottom-left (04/09/2017 11:44:35) | NEGATIVE CONTROL (Interrogation): clean low-res 320x240 interrogation room with native bottom-left white clock timestamp only. Must NOT mistake bottom-left clock for subtitle/bug. |

## 4. Suggested Evaluation Protocol (Tonight)

1. **Fetch only the exact 45–60s target windows** (never full videos) using `yt-dlp --download-sections "*MM:SS-MM:SS"` into a git-ignored scratch folder.
2. **Run full `aks` pipeline** (analytic pure-math + neural patch-inpainter fallback) on all 16 blind windows + the 7 baseline `assets/` clips.
3. **Pass criteria:**
   - **Opaque fills (`HOLD-01, 03, 06, 07, 08, 09, 10, 11, 12, 13`):** Zero boiling/glitching over shaky motion, hands, or interrogation zoom cuts; clean drop-shadow removal; no leftover Like & Subscribe card edges on `HOLD-03`.
   - **Translucent ghost stripping (`HOLD-01, 02, 03, 04, 05, 06, 10, 11`):** Zero visible `BODYCAMTUBE` / `ARRESTFLIX` / `UNPOPULAR` / `DEAD END` ghost embossing, and zero red/magenta 4:2:0 chroma halo on `HOLD-04` night strobes.
   - **Negative controls (`HOLD-14, 15, 16`) + scene text (`HOLD-08, 09`):** 0% false-positive erasure of native Axon/Motorola/bottom-left interrogation timestamps, `Walmart+` store signage, or `POLICE` cruiser decals.
