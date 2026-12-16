---
section: fixes
---

- **HTML exports are smaller.** The page script of a `--html` page was minified, then printed again with its whitespace by Vite's own pass over an ES library, so a page carried about 370 KB of indentation and line breaks; a `--html` page is now about 9% smaller.
