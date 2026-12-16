---
section: fixes
---

- **The database renderer credits a one-column key's change to the key** (#1183). A one-column primary or foreign key is drawn as its column's marker and has no row, so the lines under the column that say what changed in the key (its target, its `onDelete`) now name the key. The Inspector's "Every modification shows what changed" check no longer reports such a key, for example one whose referenced table was renamed.
