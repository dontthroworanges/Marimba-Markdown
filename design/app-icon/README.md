# App icon design

The source files and tools for the app icon, kept so other colours can be tried later.

The app uses the **orange-red** version of design **H4**. The design is three vertical sections (60 / 64 / 68 wide) with curved bottoms, every corner at radius 32 and a highlight on the darkest section. The M badge sits at the bottom left.

The explorations are on a design canvas in Claude: https://claude.ai/artifact/FU1z8PGuDeurkSsxTNNikX

## Folders

| Folder | What's in it |
|---|---|
| `sources/` | The design in its original purple, at the three detail levels the app uses: `purple-256.svg` (40px and up), `purple-32.svg` (24–36px, larger badge) and `purple-16.svg` (16–20px and the title bar, largest badge). Every colour is made from these. |
| `colors/` | H4 in each colour tried, at 256px detail. |
| `explorations/detailed/` | The first five concepts (article, stack, book, folded page, bookmark), with inner details. `previous-m-icon.svg` is the icon before this redesign. |
| `explorations/simplified/` | The same concepts without inner details, and every step from F (horizontal bands) to H4. |
| `tools/` | Scripts to recolour, render and build the icon files. |

## Trying another colour

```powershell
pwsh design/app-icon/tools/build-icon.ps1 -Base 35 -Glow 70
cargo build --release
```

This rewrites the three SVGs, the three PNGs and the `.ico` in `assets/`. `-Base` sets the hue of the sections and badge, and `-Glow` sets the hue of the soft glow at the top. Both are OKLCH hue angles. Recolouring keeps each shade's perceived lightness, so every colour keeps the same depth and badge contrast. To preview a colour without touching `assets/`, run `tools/recolor.ps1` on `sources/purple-256.svg` instead.

| Colour | `-Base` | `-Glow` |
|---|---|---|
| Purple (original) | 288 | 335 |
| **Orange-red (in use)** | **35** | **70** |
| Orange (between the two) | 43.5 | 77.5 |
| Burnt orange | 52 | 85 |
| Magenta | 345 | 20 |
| Teal | 195 | 165 |
| Blue | 258 | 225 |
| Green | 150 | 120 |

Orange-red sits in PowerPoint's colour family, blue near Word and Outlook, and green near Excel.

## Which file feeds which size

- `marimba-markdown-16.svg`: the 16 and 20px `.ico` entries and the 48px title bar PNG.
- `marimba-markdown-32.svg`: the 24, 30, 32 and 36px `.ico` entries.
- `marimba-markdown.svg`: the 40px and larger `.ico` entries, the 192px About PNG and the 256px PNG.

## Markdown file icon

Explorer shows `assets/markdown-file.ico` for `.md` and `.markdown` files once the app opens them. It copies the layout of Word's document icon, measured from Word's own icon at 256, 32 and 16px: a page with a grey border and a wide curve at its top right corner, the app's sections where Word has its picture, and the M badge where Word has its W, with a gap cut round it in the sections. At 32 and 16px the badge moves to the bottom left corner and the border is one pixel, as in Word's. `tools/build-file-icon.ps1` makes it from the three app SVGs, so run it after `build-icon.ps1` to keep the colours matched. It writes `markdown-file.svg`, `-32.svg` and `-16.svg`, `markdown-file-256.png` and the `.ico`. The exe holds it as icon resource 2, which the registration in `src/app/default_app.rs` names.

`render.ps1` renders with Microsoft Edge in headless mode. `ico.ps1` writes 32-bit BMP entries, plus a PNG entry at 256px.
