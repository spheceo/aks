# Patch Inpainter Clean Training Corpus Manifest

**Master Source Folder:** [Google Drive Root (`1MdCQJBiwwEPhF0BIxtqIHchou4kNemmz`)](https://drive.google.com/drive/folders/1MdCQJBiwwEPhF0BIxtqIHchou4kNemmz)  
**Indexed Inventory:** 4,570 video files across 256 non-empty case folders (8 empty top-level folders skipped; `(ignore) test assets` excluded; macOS `._*` AppleDouble sidecars excluded)  
**Curated Training Pool:** **45 verified-clean clips** from **41 distinct cases** · **270.9 min (4.52 hours)** usable training footage (capped at `<=6.5 min` per clip so no single incident dominates)  
**Verification Method:** Zero full downloads — 140+ candidates visually triaged via Drive thumbnails, then 71 finalists verified across 5 evenly-spaced timestamps via HTTP range-seek `ffmpeg` strips.

## Balance Scorecard

| Category | Clips | Usable Min | Share | Key Coverage |
|---|---:|---:|---:|---|
| **1. Bodycam — Daylight Outdoor** | 6 | 33.9 m | 12.5% | Sky, asphalt, driveways, foliage, Walmart lot, Axon + Motorola + non-Axon |
| **2. Bodycam — Ultra-Dark Night & Strobes** | 6 | 39.0 m | 14.4% | Pitch-black night, flashlight beams, red/blue strobes, heavy ISO grain, `.wmv`/zero-TS |
| **3. Bodycam — Indoor (Rooms, Lobbies, Retail, Jail Desk)** | 6 | 37.5 m | 13.8% | Offices, station lobby, gym, retail mall, jail counter, 4:3 + 16:9 |
| **4. Bodycam — Heavy Close-Up / Shaky Motion / Patrol Cabin** | 6 | 29.4 m | 10.9% | Close-up hands, steering wheel driving, stairs, home living room/hallway, shaky walk-throughs |
| **5. Dashcam — Front Patrol Car (Day, Night, Snow, Strobes)** | 6 | 37.2 m | 13.7% | Daylight rural/residential, winter snow highway, night headlights, ultra-wide blue strobe bloom |
| **6. Rear-Cabin / Backseat Patrol Car (IR, Color, Low-Light)** | 6 | 38.7 m | 14.3% | IR B&W behind cage, day-to-IR transition, Motorola 475kbps, daylight moving window, magenta IR cast |
| **7. Interrogation / Interview Rooms (240p AVI to 1080p)** | 6 | 39.0 m | 14.4% | Static overhead/corner cams, 2–3 people gesturing, 352×240 `.avi` to crisp 1080p |
| **8. Surveillance / CCTV / Jail Booking** | 3 | 16.2 m | 6.0% | Outdoor gas station `.avi`, jail intake hallway 1080p, night street security cam |
| **Total** | **45** | **270.9 m (4.52 h)** | **100%** | **41 distinct cases** |

### Quality & Timestamp-Zone Distribution

- **Quality / Resolution Mix:** `low_quality` (240p–480p / low-bitrate / heavy compression): **18** (40%) · `720p`: **21** (47%) · `1080p`: **6** (13%)
  *(Note: `drive_preview_max` reflects the highest Drive stream resolution when Drive's public download quota blocked direct `ffprobe` on the raw file; `native_ffprobe` indicates direct raw-container probe.)*
- **Native Timestamp Exclude Zones (avoid cropping here during training):** `top-right`: 26, `none`: 9, `top-strip`: 3, `top-left`: 3, `bottom-left`: 2, `bottom-right`: 1, `top-left+bottom-right`: 1
- **Rejected During 5-Frame Screening:** Mid-frame FOIA watermarks (`FOIA requested by John David`, `FOIA Request For Non-Commercial Use`), statutory redaction banners (`Redacted per FSS 119.071`), `WYZE`/`VideoInsight` logos, desktop media-player screen recordings, privacy-blur/pixelation sequences, black redaction boxes, and explicit nudity.

## Curated Clips Manifest

### 1. Bodycam — Daylight Outdoor

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-01` | [-RELEASE-_WALMART.mp4](https://drive.google.com/file/d/1m0iLZtT1dUMQxOWhR9HSPRB5oZg0-q6J/view) | `00:05-06:30` (6.4m / 8.4m) | `1920x1080` (1080p · 6286k) | `top-right` | `daylight`, `outdoor`, `parking_lot`, `cars`, `closeup_hands` — Walmart parking lot daylight; close hands holding phone, officers talking, bright sky/cars; capped before 07:20 face blur |
| `CLIP-02` | [20-004148_Liebenthal_Body_Cam_2.mp4](https://drive.google.com/file/d/18bs-GuUeZ9AmIyEWAD70jdLfpk9R28F7/view) | `00:15-06:45` (6.5m / 13.5m) | `1280x720` (720p · 3k) | `top-right` | `daylight`, `outdoor`, `indoor_transition`, `porch`, `driveway` — Indoor-to-outdoor daylight transition; sunny porch, patrol cruiser, residential yard & trees |
| `CLIP-03` | [PRR-2025-12686_2307-017637_White_BWC.mp4](https://drive.google.com/file/d/1S9tHZPt-kT9KowPFTcrIl_44U2dTsh76/view) | `00:05-06:35` (6.5m / 6.9m) | `1280x720` (720p · 2003k) | `top-right` | `daylight`, `overcast`, `outdoor`, `house`, `driveway` — Overcast daylight residential house, lawn, truck, officers walking |
| `CLIP-04` | [MUNIZ-2026000575.mp4](https://drive.google.com/file/d/131zZkUojGLA43MwmXJDhkuEsFel98UPZ/view) | `05:00-11:30` (6.5m / 56.5m) | `1920x1080` (1080p · 2k) | `top-strip` | `daylight`, `outdoor`, `foliage`, `driveway`, `cars` — Non-Axon Motorola Solutions BWC; dense foliage, bright sunlight, driveways, cruisers, officers walking |
| `CLIP-05` | [6965_239_032622164802_25.mp4](https://drive.google.com/file/d/1XCgbRn5U5T9LkcravOEaZMRi0tS_NSJT/view) | `00:30-07:00` (6.5m / 14.5m) | `640x360` (low_quality) | `bottom-right` | `daylight`, `outdoor`, `sky`, `building`, `trees` — Non-Axon handheld/bodycam with small red bottom-right timestamp; bright sky, trees, crime-scene tape & storefront |
| `CLIP-06` | [HarmonWeisansal_202405221911_BWC2119782-1.mp4](https://drive.google.com/file/d/1mPz5qUjeQE2nBvRu3hVpS64c800HMWBj/view) | `00:05-01:35` (1.5m / 1.7m) | `640x360` (low_quality) | `top-right` | `daylight`, `outdoor`, `parking_lot`, `truck`, `closeup_person` — Non-Axon BWC with thin white top-right timestamp; daylight lot, blue sky, white pickup, close subject |

### 2. Bodycam — Ultra-Dark Night & Strobes

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-07` | [RickyAnderson_202208300230_VHC2031788_23037281…](https://drive.google.com/file/d/11RzsYXPzKL3UNtw4oepXSl0gH0jBlqVJ/view) | `00:10-06:40` (6.5m / 10.2m) | `1280x720` (720p · 4136k) | `none` | `ultra_dark`, `night`, `flashlight`, `strobes_blue`, `closeup_hands` — Zero-timestamp ultra-dark pitch-black night BWC; flashlight beam, close hands/arms, intense blue strobes |
| `CLIP-08` | [(Extraction_1.1)_(Extraction_1.2)_Axon_Body_3_…](https://drive.google.com/file/d/1-ukjIlwsv_KMZixJ3ATqz9fmY-LfBWah/view) | `15:00-21:30` (6.5m / 179.4m) | `1280x720` (720p · 2k) | `top-right` | `ultra_dark`, `night`, `strobes_blue`, `headlights`, `parking_lot` — Heavy dark grain + blinding blue/white police strobes in night parking lot & street |
| `CLIP-09` | [BWC_28_62542_022526054130_4.mp4](https://drive.google.com/file/d/1MHCEb2x_dFJ_8vpmBGgShgegTRvUi1Tt/view) | `00:15-06:45` (6.5m / 9.4m) | `1280x720` (720p · 3278k) | `none` | `night`, `dark`, `grain`, `strobes_blue`, `indoor_doorway` — Zero-timestamp grainy night BWC; dark cruiser cabin -> residential doorway -> indoor flashing blue strobes |
| `CLIP-10` | [(Extraction_1.1)_Axon_Body_4_Video_2024-03-05_…](https://drive.google.com/file/d/1o_Et11tYuocMtZ2om8hwD99E8e7d6JRA/view) | `00:10-06:40` (6.5m / 9.0m) | `640x360` (low_quality) | `top-right` | `night`, `dark`, `street`, `houses`, `flashlight` — Dark residential street at night; flashlights illuminating people, houses, heavy low-light noise |
| `CLIP-11` | [(Extraction_1.1)_Axon_Body_4_Video_2026-03-23_…](https://drive.google.com/file/d/1V3JtVt4SHOSDdMw0Q0lC-5POzVe0AL1Q/view) | `115:00-121:30` (6.5m / 236.4m) | `1280x720` (720p · 2001k) | `top-right` | `ultra_dark`, `night`, `strobes_red_blue`, `shaky`, `emergency_scene` — Chaotic ultra-dark emergency scene saturated with blazing red/blue strobes, responders, shaky motion |
| `CLIP-12` | [Redacted-JustinDodrill_202208300222.wmv](https://drive.google.com/file/d/1kWvi_umEwz9aEHvQMgtN3uq6ywN9wO3G/view) | `00:30-07:00` (6.5m / 23.7m) | `1280x720` (720p · 1980k) | `none` | `night`, `dark`, `grain`, `wmv`, `flashlight` — Zero-timestamp .wmv night BWC walking exterior stairs/cars with flashlight; capped before 15:00 indoor blur |

### 3. Bodycam — Indoor (Rooms, Lobbies, Retail, Jail Desk)

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-13` | [(Extraction_1.1)_Axon_Body_3_Video_2022-12-11_…](https://drive.google.com/file/d/12ISaoraHLftnU_sKsnLm04oReW4jT0iA/view) | `00:10-06:40` (6.5m / 7.2m) | `1280x720` (720p) | `top-right` | `indoor`, `room`, `table`, `people_talking`, `fluorescent` — Indoor conference/interview room BWC; people standing/sitting/gesturing across desk |
| `CLIP-14` | [Axon_Body_4_Video_2026-01-09_1351_D01AH317F.mp…](https://drive.google.com/file/d/1FwRW_QIqG4BTdacYZyAS7VvmHNlIASG6/view) | `00:10-05:10` (5.0m / 6.4m) | `1280x720` (720p · 2001k) | `top-right` | `indoor`, `lobby`, `counter`, `glass_doorway`, `closeup_hands` — Indoor station lobby & counter; man talking across desk, hands on papers, glass/doorway background |
| `CLIP-15` | [Axon_Body_4_Video_2026-01-09_1344_D01AA922N.mp…](https://drive.google.com/file/d/1H_zl5c4k-5050awpqPy9GCVUOCPWtLFD/view) | `00:15-06:45` (6.5m / 8.5m) | `1152x864` (720p · 4347k) | `top-right` | `indoor`, `lobby`, `gym`, `walking`, `closeup_hands` — 960x720 4:3 Axon Body 4 indoor recreation lobby; counter, officers walking, close-up hands/notepad |
| `CLIP-16` | [(Extraction_1.2)_Juan_Castorena_Proffer.mp4](https://drive.google.com/file/d/1tu3xhjCjd1ra6cAe8D2f_RGl0GXyXw17/view) | `05:00-11:30` (6.5m / 78.5m) | `1280x720` (720p) | `top-right` | `indoor`, `conference_room`, `multiple_people`, `gesturing`, `bright` — Bright indoor room with 4+ people talking/gesturing (orange jumpsuit, attorneys, close arms/table) |
| `CLIP-17` | [(Clip_1.1)_BWC_4360_s1_at_jail_20_min_observ.m…](https://drive.google.com/file/d/1iYzTdNzPdfxh6Fv-Yj8G_8fjQBN9HvWi/view) | `01:00-07:30` (6.5m / 20.2m) | `640x360` (low_quality) | `top-right` | `indoor`, `jail_desk`, `closeup_person`, `fluorescent`, `low_res` — Indoor jail holding counter BWC; close-up seated suspect talking under harsh fluorescent lighting |
| `CLIP-18` | [(Extraction_1.1)_THEFTP-3.mp4](https://drive.google.com/file/d/1AGXm3TZR4t5JD_XTn9n3kbgnw1pouSf2/view) | `18:00-24:30` (6.5m / 28.8m) | `1280x720` (720p) | `top-right` | `indoor`, `retail_store`, `mall`, `bright_skylight`, `walking` — Indoor retail concourse/mall; walking through bright shops, signage, skylights, handheld phone close-up |

### 4. Bodycam — Heavy Close-Up / Shaky Motion / Patrol Cabin

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-19` | [(Extraction_1.1)_S36b_AXON_BWC_3925.mp4](https://drive.google.com/file/d/14sqPhrU_QOreBAGTFSmHII_POTmLy5my/view) | `01:00-07:30` (6.5m / 14.6m) | `1280x720` (720p · 1981k) | `top-right` | `shaky`, `walking`, `stairs`, `porch`, `patrol_cabin` — Dynamic walk-through: indoor room -> porch -> stairs -> patrol car steering wheel driving with close hands |
| `CLIP-20` | [Axon_Body_4_Video_2026-05-12_0844_D01AB0282.mp…](https://drive.google.com/file/d/15O9Dma-XeG7pjttrazFI-H11JMzgJF2-/view) | `00:05-01:55` (1.8m / 2.0m) | `1280x720` (720p) | `top-right` | `indoor_home`, `living_room`, `bright_window`, `outdoor_transition`, `walking` — Fast home living-room walk-through (bright window, furniture, gloved hands) out to sunny driveway |
| `CLIP-21` | [Axon_Body_3_Video_2026-06-23_2136_X60AJ815Y.mp…](https://drive.google.com/file/d/10BgfAVoP1M264yzh_KCxDpTdMOLce9g_/view) | `00:05-01:50` (1.8m / 1.9m) | `1280x720` (720p · 1974k) | `top-right` | `closeup_hands`, `shaky`, `fast_motion`, `strobes_red_blue`, `indoor_laundry` — High-motion close-up hands: dusk emergency strobes -> close hands holding phone -> laundry room gestures |
| `CLIP-22` | [(Extraction_1.1)_Axon_Body_4_Video_2024-12-13_…](https://drive.google.com/file/d/1GLTGiiwhI4-2k3zU7rD7gzt5KKIB_gD1/view) | `01:00-07:30` (6.5m / 23.8m) | `480x360` (low_quality) | `top-right` | `shaky`, `fast_motion`, `closeup_body`, `indoor_home`, `hallway` — 480x360 4:3 heavy shaky motion: snowy steps -> residential hallway/carpet/doorway walk-through |
| `CLIP-23` | [00_1d_96_2a_30_54-0007889459_Serna, Jeremiah_2…](https://drive.google.com/file/d/1zwKHPKpPRRRMKYK_R1LXS-3GJjm-pH5f/view) | `00:10-06:30` (6.3m / 6.6m) | `1280x720` (720p) | `top-strip` | `patrol_cabin`, `steering_wheel`, `daylight`, `driveway`, `porch` — Motorola Solutions BWC: patrol cabin steering wheel driving -> sunny driveway/SUVs -> shaded porch |
| `CLIP-24` | [FINAL_REDACTION-SWANSON_M_1014_CUMMING_AV_CHIL…](https://drive.google.com/file/d/1IQKmQ3b-4fLzj2s4Xt18IO_hsTqg_wCg/view) | `15:00-21:30` (6.5m / 64.9m) | `1280x720` (720p · 3275k) | `top-right` | `patrol_cabin`, `steering_wheel`, `closeup_hands`, `indoor_home`, `office` — Multi-environment patrol sequence: hands on steering wheel driving, office counter writing, indoor walking |

### 5. Dashcam — Front Patrol Car (Day, Night, Snow, Strobes)

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-25` | [AXON_Fleet_2_Video_2025-04-29_2238.mp4](https://drive.google.com/file/d/1kQ4gcq5e6q4-hfCQ2COn4l2ZTwSCGhlZ/view) | `00:30-07:00` (6.5m / 12.0m) | `640x360` (low_quality) | `top-right` | `night`, `headlights`, `parking_lot`, `driving`, `low_res` — Axon Fleet 2 night dashcam; headlights on dark lot, driving toward illuminated building |
| `CLIP-26` | [CAustin dash cam 2.mp4](https://drive.google.com/file/d/11wVBEoAuIi4i0tjJ-qbX0SD76GmhCSVo/view) | `00:10-06:40` (6.5m / 6.8m) | `640x360` (low_quality) | `none` | `daylight`, `rural_road`, `driving`, `sky`, `traffic` — Zero-timestamp daylight dashcam; suburban/rural driving, blue sky/clouds, moving vehicles |
| `CLIP-27` | [(REDACTED)_Axon_Fleet_3_Front_Camera_Video_202…](https://drive.google.com/file/d/16RLDmh0mKQtthySTn2aj656lSOAvedGu/view) | `00:30-07:00` (6.5m / 46.8m) | `1280x514` (720p) | `top-right` | `daylight`, `residential`, `driving`, `ultrawide`, `hood_glare` — Ultra-wide 1280x514 Axon Fleet 3 daylight residential street driving & parked patrol view |
| `CLIP-28` | [Final_Redaction_(1908)_4TCI_-_Dash_Camera-2.mp…](https://drive.google.com/file/d/1EXGT62vAKr3b5hukrGPu4PxXKi0LoJm_/view) | `00:30-07:00` (6.5m / 13.0m) | `640x258` (low_quality) | `top-right` | `ultra_dark`, `night`, `highway`, `strobes_blue`, `headlights` — Ultra-wide night highway dashcam with intense blue strobe bloom over windshield & hood |
| `CLIP-29` | [(Extraction_1.1)_AXON_Fleet_2_Video_2024-04-17…](https://drive.google.com/file/d/1DDZtO0U3eE-cUkdTP-O0F98F7MhPMTeg/view) | `00:10-04:50` (4.7m / 4.9m) | `640x360` (low_quality) | `top-right` | `night`, `city_driving`, `traffic_lights`, `headlights`, `strobes_blue` — Axon Fleet 2 night city driving; red/green traffic signals, oncoming headlights, blue cruiser strobes |
| `CLIP-30` | [BrandonStorer_Dash_REDACTED_202401120901_PD500…](https://drive.google.com/file/d/1sXdpIYyc6YCP1ziC9LuZcxn4GmwNnnYl/view) | `02:00-08:30` (6.5m / 20.1m) | `640x356` (low_quality) | `none` | `daylight`, `snow`, `winter_highway`, `overcast`, `officers_walking` — Zero-timestamp snowy winter highway dashcam; overcast sky, snowbanks, RV, officers walking on road |

### 6. Rear-Cabin / Backseat Patrol Car (IR, Color, Low-Light)

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-31` | [C063388_2305-003414_BWC-1_Snow.mp4](https://drive.google.com/file/d/1htVkDDPsceuZdZGZewclbBAg-fZw2eGf/view) | `00:30-07:00` (6.5m / 18.2m) | `1280x720` (720p) | `top-right` | `ir_bw`, `night`, `backseat`, `partition`, `person_moving` — Axon Fleet 2 IR B&W rear cabin; cuffed suspect sitting, turning & talking behind steel partition |
| `CLIP-32` | [(Clip_1.1)_Axon_Fleet_3_Interior_Camera_Video_…](https://drive.google.com/file/d/1BMi52N3XPHUagPF9tCTk-Yh2cpkuZ2e9/view) | `18:00-24:30` (6.5m / 61.4m) | `480x360` (low_quality) | `top-right` | `day_to_ir`, `backseat`, `color_and_bw`, `low_res`, `4_3_aspect` — 480x360 4:3 Axon Fleet 3 rear cabin; color-to-IR lighting transition with moving seated suspect |
| `CLIP-33` | [REDACTED_PETERS_IN-CAR.mp4](https://drive.google.com/file/d/114PRnGPdIqYGqT0VNTcEfzlE94J3-j74/view) | `00:30-07:00` (6.5m / 15.9m) | `960x720` (720p) | `top-right` | `ir_bw`, `night`, `backseat`, `partition`, `4_3_aspect` — 960x720 4:3 IR B&W patrol backseat; seated older man shifting/talking in low-light cabin |
| `CLIP-34` | [(Extraction_1.1)_Snoek_Backseat_(36_min).mp4](https://drive.google.com/file/d/17wnE6KOfUR6mCm4tQ0QxZ21p0T4bDroU/view) | `02:00-08:30` (6.5m / 36.2m) | `640x356` (low_quality · 475k) | `top-strip` | `low_bitrate`, `backseat`, `color_lowlight`, `person_moving`, `non_axon` — Motorola WatchGuard low-bitrate (475 kbps) rear cabin; active subject leaning/moving/talking |
| `CLIP-35` | [Released_Punsky_REAR_AVOCADO_BLVD_IRONWOOD_AVE…](https://drive.google.com/file/d/104TS3Ky2MIZNMUeb1NlR600hmpi1ioKd/view) | `04:00-10:30` (6.5m / 42.3m) | `640x360` (low_quality) | `top-right` | `daylight`, `color`, `backseat`, `moving_background_window`, `low_res` — Daylight full-color rear cabin; bright trees/road moving rapidly through rear window behind suspect |
| `CLIP-36` | [Arrest_Cruiser_Camera_Video_3-22-23_-_John_Car…](https://drive.google.com/file/d/1J8yz3AODMyzDFMmuQN_g25wgummLxxl0/view) | `00:10-06:20` (6.2m / 6.5m) | `720x480` (low_quality · 3k) | `top-left` | `purple_ir_cast`, `low_res`, `backseat`, `partition`, `non_axon` — 720x480 non-Axon cruiser backseat with magenta/purple IR-filter color cast & top-left ICM timestamp |

### 7. Interrogation / Interview Rooms (240p AVI to 1080p)

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-37` | [Unknown_video5-202208250959_Interview1-2 (1).m…](https://drive.google.com/file/d/16VIfd5qZh1-aHNbJI4DYnDg-jEYU2ugv/view) | `02:00-08:30` (6.5m / 17.8m) | `528x360` (low_quality) | `none` | `static_cam`, `indoor`, `3_people`, `gesturing`, `low_res` — Zero-timestamp low-res overhead interview room; 3 people gesturing actively across table |
| `CLIP-38` | [Redacted_for_Public_Release_Axon_Interview_-_R…](https://drive.google.com/file/d/11sqisuvwPM_FDVEA_k8we8DWjewhxp_S/view) | `01:00-07:30` (6.5m / 19.7m) | `1920x1080` (1080p) | `bottom-left` | `static_cam`, `indoor`, `2_people`, `gesturing`, `sharp_1080p` — Crisp 1080p Axon Interview overhead cam; man & woman gesturing across white table; capped before 17:19 black box |
| `CLIP-39` | [video833_1.avi](https://drive.google.com/file/d/1blTO8lp9Uu9a2r-mlthZVbNdHRcrDeIF/view) | `145:00-151:30` (6.5m / 302.2m) | `352x240` (low_quality) | `none` | `static_cam`, `ultra_low_res`, `240p`, `avi`, `heavy_compression` — Zero-timestamp 352x240 CIF/VHS-grade .avi interview room; blocky compression with people walking & gesturing |
| `CLIP-40` | [Final_Redaction_-_Axon_Interview_-_Soft_IR_-_C…](https://drive.google.com/file/d/1yQ4msbm1FMVf_t63WFSErFy6227tcYb2/view) | `06:00-12:30` (6.5m / 67.0m) | `1920x1080` (1080p · 1316k) | `bottom-left` | `static_cam`, `soft_interview_room`, `armchairs`, `2_3_people`, `sharp_1080p` — Crisp 1080p (1316 kbps) soft interview room with armchairs & round table; 2-3 people conversing |
| `CLIP-41` | [Hard Interview_Woodland PD_20251216220300_2025…](https://drive.google.com/file/d/1Cmlvogz2bR_2HphW-9__DbAl-mT-hex2/view) | `16:00-22:30` (6.5m / 58.4m) | `640x320` (low_quality) | `top-left+bottom-right` | `static_cam`, `indoor`, `3_people`, `gesturing`, `low_res` — Wide low-res interrogation room with 3 people gesturing across table; top-left timestamp + tiny bottom-right cam label |
| `CLIP-42` | [1_26_2019 11_22_59 AM (UTC-05_00).avi](https://drive.google.com/file/d/1vWanV3dKos_BazGNbQnKGp_z0Fv84oSm/view) | `52:00-58:30` (6.5m / 79.0m) | `540x360` (low_quality · 295k) | `top-left` | `static_cam`, `low_bitrate`, `avi`, `heavy_compression`, `3_people` — Heavily compressed 295 kbps .avi interview room (4:3 active area); suspect & detectives showing photos |

### 8. Surveillance / CCTV / Jail Booking

| ID | Google Drive Link | Usable Range (Full) | Res / Tier | TS Exclude | Scenario Tags & Notes |
|---|---|---|---|---|---|
| `CLIP-43` | [ch14_20220304073000.avi](https://drive.google.com/file/d/1o7YH3Vf4fWvjRRmBG-qkr_VeWEcncPzS/view) | `00:05-05:15` (5.2m / 5.3m) | `1920x1080` (1080p · 3735k) | `none` | `daylight`, `outdoor`, `gas_station`, `traffic`, `trucks` — Zero-timestamp 1080p .avi outdoor gas-station CCTV; moving trucks, fuel pumps, road traffic |
| `CLIP-44` | [Essert Release - Booking.mp4](https://drive.google.com/file/d/1TeV2Tj9sQs2Ejpp7xSn3RgIenRR1M6AX/view) | `00:05-05:55` (5.8m / 6.0m) | `1920x1080` (1080p · 3741k) | `none` | `indoor`, `jail_booking`, `hallway`, `multiple_people`, `sharp_1080p` — Zero-timestamp 1080p jail booking/intake hallway CCTV; officers & detainees walking through counter area |
| `CLIP-45` | [03-03-22_at_2352_to_2357.MP4](https://drive.google.com/file/d/1KDYo0mYqljJsqP_ZFqOZvYE7hfiW2NTU/view) | `00:05-05:20` (5.2m / 5.4m) | `1280x720` (720p · 694k) | `top-left` | `night`, `outdoor`, `street`, `headlights`, `green_cast` — Low-bitrate (694 kbps) night outdoor security camera; passing car headlights, wet glare, green night tint |

## Holdout Test Set & Wild Overlay Catalog (Next Step)

- **Local baseline holdouts (untouched, never trained on):** 4 `bodycam_*` + 3 `interrogation_*` clips in `assets/` (see `assets/README.md`).
- **Pending incoming YouTube links:** Once shared, we will catalog real-world overlay/watermark/subtitle shapes, halos, and boxes and append unseen holdout clips here and to `docs/inpainter_dataset_manifest.json`.
