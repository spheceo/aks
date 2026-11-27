# assets

Test footage for the engine. Videos are gitignored.

## Naming

```
<footage>_<targets>_<challenges>_<nn>.mp4
```

| Part | Values | Notes |
|---|---|---|
| `footage` | `bodycam`, `interrogation` | Type of source footage. |
| `targets` | `logo`, `subs`, `text` | What needs removing, joined with `+`, always in this order. |
| `challenges` | tags below, joined with `-` | 1–3 tags for what makes it hard. Most important first. |
| `nn` | `01`, `02`, … | Counts up per `footage`. |

**Targets**

- `logo`: watermarks, channel logos, bugs.
- `subs`: subtitles and captions.
- `text`: any other on-screen text (titles, name tags, timestamps). Not text on clothing.

**Challenge tags**

- `large`: covers a big part of the frame.
- `small`: tiny or thin; easy to miss.
- `translucent`: semi-transparent; background shows through.
- `opaque`: solid; nothing shows through, so it can't be undone with math.
- `overlap`: sits over people or motion, not empty background.
- `moving`: changes position over time.
- `intermittent`: appears and disappears.
- `lowres`: 480p or lower.
- `dark`: low light or night.
- `shaky`: camera motion (typical of bodycam).

Add new tags here before using them.
