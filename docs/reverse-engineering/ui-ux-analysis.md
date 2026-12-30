# UI/UX analysis

No Wispr Flow app UI was observed (app not installed). The visual direction comes from the user's screenshot of the public wisprflow.ai site: cream page, deep green announcement bar, serif display type with italic emphasis, pale lilac primary button with a dark outline, beige segmented pill navigation. Only the *palette and typographic approach* are borrowed; the name, mark, copy and layout are ScreamFlow's own, and no Wispr assets are used.

## Design system (`src/styles/app.css`)
- **Tokens only.** All colour, radius and spacing values are CSS variables: cream `#fffeea`, ink `#1a1a17`, deep green `#064e3f`, lilac `#efd9ff`, hairline `#e3e1c6`, one danger red. Spacing scale 4/8/12/16/24/32/48; radii 6/8/14/pill.
- **Type.** System serif stack (Iowan Old Style / Palatino / Georgia) for page titles and numbers, Segoe UI Variable for everything else. Section labels are small uppercase tracked captions. No web fonts are loaded (CSP and offline use).
- **One control set.** `.btn` (default, primary lilac, quiet, sm), `.input` (also selects and textareas), `.switch`, `kbd` keycaps. Disabled states are flat and neutral.
- **One row pattern.** Settings, lists, steps and stats all use hairline-separated rows rather than cards or shadows.
- **Light theme only.** A partial dark theme would be inconsistent; the window title bar is forced light to match.
- No gradients, glows or multi-colour accents.

## Screens
- **Shell:** bordered top bar with wordmark, segmented tab control and a status indicator; a green notice strip appears only when no API key is saved. Content is a single 680 px column; scroll resets on tab change.
- **Home:** title, shortcut as keycaps, a three-step checklist that ticks off the API key, and an all-time usage grid.
- **History, Vocabulary, Settings:** same header pattern (eyebrow, serif title), grouped rows, inline add forms.
- **Overlay:** 220x96 transparent always-on-top click-through pill at bottom centre in the same green and cream; level bars while recording, spinner while processing, brick red for errors (4.5 s). It never takes focus.
- **Window:** closing hides it to the tray.

## Verified vs not
Verified by screenshots of the running dev build (Home, History, Settings, Vocabulary, light title bar, tray/app icon). Not checked: narrow-window layout below 720 px, keyboard-only walkthrough, screen-reader output, overlay in its new colours, high-DPI scaling other than this machine's.
