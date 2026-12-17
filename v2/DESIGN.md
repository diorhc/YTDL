# Design

Operate surface: a tool used for a minute at a time, at home, often in the evening.

## World
Graphite and paper with one signal colour. The accent is a recording-light
vermilion used only for the primary action, progress and the live dot, never
as decoration. Dark is the default when the system asks for it; light is warm
paper, not white.

## Type
Onest (variable, Latin + Cyrillic, self-hosted in `static/fonts`), tabular
numerals for percentages, sizes, speed and time. Other scripts (CJK, Thai,
Devanagari, Arabic) fall back to the system font.

## Composition
- First screen: the dock alone, optically centred. Top tier: the link, paste
  and one accent "Next" button. Bottom tier: chips that say what will happen
  (site found, video container, browser sign-in) and the paste shortcut.
- After a link is read, the dock rises and the video sheet unfolds below it:
  three steps (read, choose, save), preview, facts, quality choice, audio, trim.
  All quality buttons are equal; the accent belongs to "Next" and progress only.
  A faint blur of the thumbnail sits behind the sheet, never more than a glow.
- Downloads are rows in a list under the sheet, not cards; history and settings
  are side sheets (they open from the left in right-to-left languages).
- No sounds.

## Language
22 languages, the same list as v3 (`static/locales/*.json`, `static/i18n.js`).
The system language by default, a manual choice in Settings. Server messages
are translated by their English text. Arabic and Persian flip the layout.

## Motion
Motion (`static/vendor/motion.js`). One authored moment: the dock rising and
the sheet unfolding (spring, no bounce). Rows enter and leave with height and
opacity; progress is a scaled bar. Everything is skipped under
`prefers-reduced-motion`.

## Terminal panel (tui.py)
The same world in Textual: graphite, one vermilion. A header with a hairline
under it and a status pill (`● Running :5005` / `○ Stopped`). A port clash is an
amber notice, not a log line. The menu marks the current item with a vermilion
`→` and shows each item's key on the right; a busy task spins in its own item.
Versions are right-aligned. With phone access on, a QR code (black on white
whatever the terminal theme) sits beside them. The log is coloured by outcome:
green done, amber warning, red failure.
