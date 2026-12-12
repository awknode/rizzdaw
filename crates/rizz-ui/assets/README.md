# rizz-ui bundled assets (SPEC §6.2)

| Asset | Source | Version | License |
|---|---|---|---|
| `fonts/Inter-{Regular,Medium,SemiBold}.ttf` | https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip (`extras/ttf/`) | 4.1 | SIL OFL 1.1 — `fonts/Inter-LICENSE.txt` |
| `fonts/JetBrainsMono-{Regular,Medium}.ttf` | https://github.com/JetBrains/JetBrainsMono/releases/download/v2.304/JetBrainsMono-2.304.zip (`fonts/ttf/`) | 2.304 | SIL OFL 1.1 — `fonts/JetBrainsMono-OFL.txt` |
| `icons/*.svg` | https://github.com/lucide-icons/lucide/releases/download/0.468.0/lucide-icons-0.468.0.zip (`icons/`) | 0.468.0 | ISC — `icons/LICENSE-lucide.txt` |

The files are unmodified. Icons are recoloured at load time (the SVG
`currentColor` is replaced with white so egui can tint them) and rasterized at
the current DPI scale.
