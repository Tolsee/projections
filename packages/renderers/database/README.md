---
description: "Built-in database renderer: relationship-aware ERD cards"
---

# Database renderer

`@githubnext/projections-renderer-database` presents `database/v0` extractions
and comparisons as relationship-aware ERD cards. It handles the definition
renderer names `database` and `schema` (the prototype's name).

## Extraction shape

<!-- prettier-ignore -->
| Entity kind | Presented as | Data |
|---|---|---|
| `table` | A card, its name led by the `table` icon | |
| `view` | A card with a dashed border, labeled *view*, its name led by the `table` icon (a view is queried as one) | |
| `column` | A row of the table that `contains` it (any relationship from a table to a column) | `type` (required), `databaseType`, `nullable`, `list` |
| `enum` | A card, labeled *enum*, its name led by the `symbol` icon (an enum is a type), with a row per value; a column typed by it (any relationship from the column to the enum) links to it with a dotted line | `values` (strings or `{name}`) |
| `primary-key`, `index`, EF Core's `unique-key` and `check-constraint`, or `constraint` with `data.type` (`primary-key`, `foreign-key`, `unique`, `index`, `check`) | Part of its table (below) | `columns` or Prisma's `fields` (column names), optional `table` |
| anything else | A tag under the cards | |

Keys and indexes belong to their table: the table that holds them (a
relationship from the table), else `data.table`, else the table of the columns
they constrain. A single-column primary key or foreign-key constraint is its
column's `PK` or `FK` marker, which is selectable as that constraint and takes
its status; one that arrives or leaves with its column is part of the column's
change, whose fill shows it, and reads at the row's text strength. Every other
key (a composite primary key, a unique, an index, a check) is a row of its
table's card, under the columns and ruled off from them: its kind (`PK`, `FK`,
`UK`, `IX`, `CK`), the columns it covers, and its own name when it isn't just
its kind and columns (`loan_member_due`, `IX_Users_Email`). A column in a
composite primary key that is also a foreign key is marked `FK`; the composite
key has its own row. Only keys of no table, and kinds the renderer doesn't know,
are tags: centered, in balanced lines.

A column shows the most specific type it states: its native database type
(`databaseType`, such as `varchar(200)`) when the extractor knows it, otherwise
`type`, with `[]` when it holds a list (`data.list`, Prisma's `String[]`) and
`?` when nullable; the declared type behind a native one (Django's `CharField`)
is in its tooltip. Types are identifiers, in the theme's monospace font. So a
change like `varchar(120)` to `varchar(200)` reads as a type change, a column
that becomes or stops being a list reads as a type change too (`String` to
`String[]`), and a changed column's status word for assistive technology and its
tooltip add it (`Modified, type varchar(120) to varchar(200)`).

Foreign keys are `foreign-key` or `relation` relationships, either column to
column, or table to table with `data.columns` and `data.principalColumns`
(column labels). A key column with `data.primaryKey: true` is also a primary
key. A `many-to-many` relationship between two tables (Prisma's implicit
relations) links their headers with no arrowhead, since neither table depends on
the other. Columns order primary keys first, then foreign keys, then by name.

Every name, type, key and value is data and shows whole; nothing in the renderer
ellipsizes it. Text is measured in the fonts it is drawn with (a canvas reads
the computed font of each kind of text), and cards are as wide as their widest
header (subject icon, name, kind label and the room for the status words that
card can show; none when the comparison doesn't change it) and row on one line,
up to 440px, where the frame has room. Where it doesn't, text wraps: first after
`_ . / - , :` or a space, then at case and digit changes, then between
characters; a row's second part (a column's type, a key's name) goes under the
first, a header's kind and status go under its name, and the row or header grows
to fit. The view draws exactly the lines the layout counted.

Tables rank from referenced (principal) tables on the left to dependent tables
on the right, and each foreign key links its dependent row to the principal row,
routed around any card it would cross. When the ranks don't fit the frame's
width, cards stack in one column and links run in lanes along the left gutter.
When a lane for each foreign key would be wider than the cards (a large schema's
lanes, one for each key whose span overlaps another's, can outgrow any frame),
the keys to one row share a lane instead: a trunk from the topmost of them to
the bottommost, which each leaves on a branch of its own into its own port and
arrowhead (`LaneSharing` in `src/stack-layout.ts`). A large schema's keys mostly
reference a few hub tables, so it takes about as many lanes as it has hubs. A
hovered or selected link, or a hovered or selected table's, is drawn again over
the others (the kit's `raisedEdges`), so it reads whole along a shared trunk.
When even shared lanes would be wider than the cards, the ranks wrap: each
rank's cards fill columns of one shared height, a tall rank continuing in the
next column, so the schema becomes a grid of about a desktop stage's proportions
(16:10) rather than one tall column, and never wider than the frame shows at the
opening floor (`wrappedRoom`), so it scrolls down rather than sideways, unless
its ranks alone are wider. A link crossing a column there runs in a band above
its cards, and a comparison's stages keep every card in its column, so no link
sweeps behind a card that moves. The layout's rules are `layoutPlan` in
`src/layout-plan.ts`. The schema, with its keys and indexes, opens fitted to the
frame (scaled down to fit both dimensions) and centred, unless that draws its
text below the kit's 8 px opening floor: then it opens at the floor on its top
row of tables (the kit's `contentStart`, so a stack's gutter of link lanes can't
fill the view), a diff on its first change, an item the host focuses
(`--entity`) centred, and scrolls. Zoom in enlarges it and Fit to view returns
to all of it.

## Comparisons

Changes follow the comparison's steps. The state before the first step and after
each step is laid out with one shared card width and layout mode, so the frame
never zooms. Columns are ranked once over every stage, and each stage keeps the
cards the next one shows in that one's order, so cards keep their relative
columns and order from Before to After: an added card inserts without reordering
the others. Within a step, leaving cards, rows (columns, keys and enum values
alike), links and tags fade as the layout closes their gap, and arrivals fade in
as it opens room, inside their own card. A row that changes order (for example a
column that becomes a foreign key) fades out, lets its neighbours close and open
the gap, and fades in at its new place rather than sliding through them. Links
never outlast their cards or rows. A column's label and type switch halfway
through its own step.

In the Changes scope, a comparison with no changes draws a short "No schema
changes" state (the noun the built-in schema extractors give their definitions,
`presentation.noun`), as every kit renderer does in that case, rather than the
whole schema; All draws the whole schema.

Change status is text in reserved space, never color alone, reserved at all
times so nothing moves when it appears: each table header ends in a status cell
with the word (`+ Added`, `− Removed`, `~ Modified`, `→ Renamed`); each column,
key and value row ends in a two-character glyph cell (`+ − ~ →`), with the word
for assistive technology and as its tooltip, so types keep nearly all their room
(a column that stays while its marker constraint changes, or while it gains or
loses a key role, is modified: its glyph says `~`, never the constraint's own
`+` or `−`, which its marker carries, and the diff says the role under it, such
as `Now a foreign key to Order` or `No longer the primary key`); and each free
tag has a status tab under it. Rows of a wholly added or removed table share
their table's status (screen readers still hear each row's). Leaving links are
dashed while emphasized. Status text, link colors and tag tints use only the
host's change highlighting, so nothing looks changed at either endpoint or for a
single extraction.

A dozen or more tables, views or enums removed together (or added together) fold
into one card in the removed (or added) style, its header alone, counting them
with the definition's noun: `48 tables removed`. A schema's tables share one
namespace, so they fold whatever their foreign keys reach. Their columns, keys
and links fold with them; a foreign key from one of them to a table that stays,
or a column typed by an enum that stays, is drawn once from the card's header. A
dozen or more columns or keys removed together from a table that stays fold the
same way into one row of it, `14 columns removed`. Activating a fold, or a link
drawn from it, opens its items in place; it stays, labeled
`Hide 48 removed tables`, as the way to fold them again. A fold presents its
items to the host (`data-entity-aliases`), so selecting, hovering, filtering or
focusing (`--entity`) one finds it. A comparison that drops a whole schema stays
a frame the host can draw.

## Diff mode

The renderer declares all four comparison modes; `diff` draws one static schema
holding both revisions. Every card, row, key, enum value, link and tag of either
revision is laid out once with the same ERD layout (survivors in their After
version, removed ones in their Before version where they were; an enum card
holds the values of both), so nothing overlaps. Changes are marked in place with
the kit's change marks, and change colours never nest: only the innermost
changed elements are coloured. Added rows are green, removed ones red with their
names struck through, modified ones amber unless they hold a coloured value
change (which marks the change instead, leaving the row neutral), and links take
their change's colour (a removed one dashed). A card that holds changed rows, an
added or removed table included, stays neutral, with no fill and a neutral
border (dashed when the table is removed); its status badge keeps its change's
colour. A changed column or key takes a row slot under it per change, in words
from its data: `Type changed` (its old type struck through under the new one),
`Made required` or `Made optional` (its `nullable` going from `true` to `false`
or back), `Renamed` (its old name struck through), `Columns changed`, or the
names of its other changed fields. Rows keep their status glyph, with the word
for assistive technology.

The host's summary bar, along the bottom of every view, counts the schema in its
own words: tables, columns, primary keys, foreign keys (`foreign-key` and
`relation` relationships alike), indexes, constraints and enums, each with its
changes in a comparison (`5 tables +1 · 24 columns +8 ~2`). The relationships
that only attach a row to its table, or a key to the table it references, are
structure, not figures. Then what the counts can't say, each filtering to its
rows: columns of tables in both revisions whose type changed or that were made
required or optional, tables, views, enums, columns, keys and other entities
renamed, and the enums' values, which are data rather than entities
(`2 column types changed · 5 enum values +2`; the values in one revision too).
The view draws no summary line. Every tint follows the host's highlighting, so
with highlighting off the diff draws plainly in the same boxes.

## Options and accessibility

- The host-drawn zoom actions (the kit's `zoomControls`): Zoom in enlarges the
  fitted schema, Fit to view returns to it, and Zoom out stops there;
  Ctrl/⌘-wheel and pinch zoom too, and a zoomed schema scrolls. Zoom scales the
  laid-out schema, so it never reflows it.
- The host-drawn `showRelationships` toggle ("Relationships", on by default)
  hides foreign-key links and reclaims the stacked gutter.
- Tables, enums, columns, keys, key markers and tags report selection; the
  host's selection is shown and scrolled into view; Escape clears it. Key roles
  carry text for assistive technology, not only color.

## Fixtures

`fixtures/prisma-shop-{before,after}.json`,
`fixtures/prisma-partners-{before,after}.json` (a partner program of 14 tables
retired at once), `fixtures/prisma-lists-{before,after}.json` (list columns, two
of which become or stop being lists),
`fixtures/django-library-{before,after}.json` and
`fixtures/django-migrations-{before,after}.json` are real extractions by
`prisma-schema`, `django-schema` and `django-migrations` of the small projects
in `fixtures/prisma-shop/`, `fixtures/prisma-partners/`,
`fixtures/prisma-lists/`, `fixtures/django-library/` and
`fixtures/django-migrations/` (a Django app's committed migrations), regenerated
with
`node packages/renderers/database/fixtures/make-schemas.mjs --python <python with Django>`.
`fixtures/ecto-storefront-{before,after}.json` are `ecto-schema`'s extractions
of its own `tests/fixtures/storefront/{v1,v2}`; its tests check them and
`PROJECTIONS_UPDATE_GOLDEN=1 cargo test -p projections-extractor-ecto-schema`
regenerates them. `fixtures/go-orm-forge-{before,after}.json` are
`go-orm-schema`'s extractions of its `tests/fixtures/forge/{v1,v2}`, regenerated
the same way with `-p projections-extractor-go-orm-schema`.
`fixtures/laravel-helpdesk-{before,after}.json` are `laravel-schema`'s
extractions of its `tests/fixtures/helpdesk/{v1,v2}`, regenerated the same way
with `-p projections-extractor-laravel-schema`. `fixtures/invoicing-*.json` are
EF Core–shaped synthetic extractions.
