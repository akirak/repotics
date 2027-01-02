# Repotics

Repotics brings engineering principles to indie projects as a native desktop workbench. This glossary fixes the words we use across the application, its project surfaces, and its Structurizr diagram engine.

## Language

**Workspace**:
The Structurizr model, views, styles and documentation that Repotics receives from a **Workspace file**. The sole source of truth for what Repotics draws.
_Avoid_: architecture file

**Project**:
A directory containing source code that holds zero or more **Workspace file**s. A project with no **Workspace file** is blank.
_Avoid_: folder

**Project index**:
The derived catalog of a **Project**'s files and the **View**s, documentation sections and ADRs of its loaded **Workspace file**s that **Quick open** searches. **Project** files remain the source of truth; deleting the index changes nothing about the project.
_Avoid_: project cache, cache database

**Workspace file**:
A file holding one **Workspace**, either a `workspace.json` JSON file or a Structurizr DSL file (`*.dsl`).

**User settings**:
The per-user choices Repotics reads at startup from a TOML file under XDG config home, such as the page theme and **External editor**. Every **Project** shares them.
_Avoid_: preferences, user configuration (a **Workspace** carries its own `configuration` object)

**External editor**:
A separate application that edits the file holding a **Project document** or **Workspace file**. Repotics launches it with the configured editor command and neither edits nor reloads the file itself.
_Avoid_: editor (alone, ambiguous with **Edit mode**), layout editor

**Application command**:
A user-invokable operation in Repotics's command catalog, offered under one stable title, with an optional **Shortcut** and rules for when the operation is available. Every Application command has a place in the **Menu bar** and the **Command palette**: the Menu bar shows it disabled when unavailable, and the palette lists it when available. Operations that are neither Application commands nor **Palette command**s, such as *Quit*, *About* and opening the **Command palette**, never appear in the Command palette.
_Avoid_: action, menu item (that is one place an operation appears)

**Palette command**:
An operation in Repotics's command catalog, offered under one stable title, with an optional **Shortcut** and rules for when it is available, that appears only in the **Command palette** and never in the **Menu bar**. The Command palette lists an available Palette command alongside available **Application command**s; *Close tab* is one.
_Avoid_: menu command, hidden command

**Command palette**:
The surface that lists available **Application command**s and **Palette command**s filtered by title, shows each command's **Shortcut** when it has one, and invokes the selected command. The **View menu**'s *Command palette* item opens it.
_Avoid_: command completion interface, completion menu, command menu

**About dialog**:
The in-window dialog that *About* opens: Repotics's name, version, description, license and copyright, with one *Close* action.
_Avoid_: about box, about window, about panel

**Workspace overview**:
The curated summary of a loaded **Workspace**: its name, description, **Workspace file** path and kind, last modified date, and counts of people, software systems, elements, relationships, **View**s, documentation sections and ADRs. The Dashboard and the **Overview dialog** show it.
_Avoid_: metadata, meta information, workspace card

**Workspace selector**:
The combobox in the Dashboard that chooses the loaded **Workspace file** from the **Project**'s discovered workspace files. It replaces the list of workspace files.
_Avoid_: workspace picker, workspace dropdown, workspace file list

**Overview dialog**:
The in-window dialog the **Header**'s overview button opens: the **Workspace overview** when a **Workspace** is loaded, otherwise the **Project overview**, with one *Close* action.
_Avoid_: info modal, info popup, info dialog

**Project overview**:
The **Overview dialog**'s summary of a **Project** with no loaded **Workspace**: its directory path, **Project document** and **Project ADR** counts, and **Workspace file**s.
_Avoid_: project info, project summary

**Quick open**:
The surface that lists a **Project**'s files and the **View**s, documentation sections and ADRs of its loaded **Workspace file**s filtered by a typed query, and opens the selected result. It is not the **Command palette**.
_Avoid_: completion interface, command palette (that lists **Application command**s), file picker (that is the operating system's dialog)

**Shortcut**:
The key combination bound to an operation, whether an **Application command**, a **Palette command** or a menu operation such as *Quit*.
_Avoid_: accelerator, keybinding, hotkey

**Application menu**:
The macOS **Menu bar**'s leading menu named Repotics, holding *About Repotics*, *Services* and *Quit Repotics*. Linux has no application menu: *Quit* sits in the **File menu** and *About* in the **Help menu**.
_Avoid_: main menu, app menu

**Menu bar**:
The application's top-level menus: the operating system's menu bar on macOS, and a bar at the top of the window on Linux. Both hold the **File menu**, **Edit menu** and **View menu**; Linux adds the **Help menu**, and macOS starts with the **Application menu**.
_Avoid_: main menu

**Header**:
The horizontal row below the **Menu bar** while a **Project** is open: the Dashboard, C4 and Documentation page tabs on the left, followed by a **Closable tab** for each open document, with Documentation shown when the **Project** has documentation sections, **Project document**s, workspace ADRs or **Project ADR**s, and the loaded **Workspace**'s name (or the **Project**'s directory name when no workspace is loaded), the overview button and the theme toggle on the right.
_Avoid_: toolbar, app bar, navbar

**Closable tab**:
A **Header** tab that displays one document — a documentation section, **Project document**, workspace ADR or **Project ADR** — without the Documentation sidebar, and carries a close button. Each **Project** remembers its open closable tabs, their order and any default closable tab the reader closed; root `README.md` and `GLOSSARY.md` **Project document**s open in closable tabs by default. A workspace document's closable tab belongs to its **Workspace file** and loads that workspace file again when activated.
_Avoid_: document tab, pinned tab, closable document tab

**Document header**:
The title area above a rendered document in the Documentation page and in a **Closable tab**: a chip for a documentation section (`workspace:` followed by its **Workspace file** basename), a workspace ADR (its documentation scope) or a **Project ADR**; metadata badges; the document title; and the document controls on the right, including the *Open with editor* icon button on both surfaces and the *Open in tab* icon button in Documentation. A **Project document** shows no chip.
_Avoid_: doc header, document title bar, document type label

**Find bar**:
The bar below a rendered document's **Document header** that *Find in document* opens to search the text the document body renders. It highlights every **Match** with the current one distinct, shows the match count, moves between matches with wrap-around, and closes on Escape or when the displayed document, **Closable tab** or page changes.
_Avoid_: in-page search, search bar, find widget

**Match**:
One case-insensitive occurrence of the **Find bar**'s query in the text the displayed document body renders. The **Find bar** highlights every **Match** and scrolls the current one into view.
_Avoid_: hit, occurrence, search result

**Sticky entry**:
A **Recently visited** row for a document that is in a **Closable tab**. It is recorded once when the document enters a tab, appears highlighted above the ordinary rows in closable-tab order, never moves or duplicates on later visits, opens its **Closable tab** when selected, and returns to its ordinary place in the history when the tab closes.
_Avoid_: pinned entry, pinned history entry

**File menu**:
The **Menu bar**'s menu for opening windows and project commands: *New window*, *Open directory*, **Quick open**, *Open workspace file with editor*, the **Recent menu**, *Save layout*, *Discard changes* and, on Linux, *Quit*. On macOS *Quit* sits in the **Application menu**.

**Recent menu**:
The **File menu**'s submenu that lists **Recent project**s and **Recent workspace file**s in separate sections, projects first.
_Avoid_: recent list, recent files menu

**Recent project**:
A **Project** the author opened before, listed newest first in the **Recent menu** and the wizard. Selecting it opens the project, or brings the instance already showing it to the front.
_Avoid_: recent directory

**Recent workspace file**:
A **Workspace file** the author loaded before, paired with the **Project** directory it was opened under. Selecting it in the **Recent menu** opens that project and loads that workspace file.
_Avoid_: recent workspace (that is the model), recent file

**Edit menu**:
The **Menu bar**'s menu for file and layout editing: *Open with editor*, *Undo*, *Redo*, *Edit layout*, *Done editing*, *Calculate layout*, the *Align* submenu, the *Distribute* submenu and the *Linear* submenu (*New issue (Linear)*).

**View menu**:
The **Menu bar**'s menu for reader pages and tools: *Dashboard*, *C4*, *Documentation*, *Workspace ADRs*, *Find in document*, *Toggle theme* and *Command palette*.

**Help menu**:
The Linux **Menu bar**'s menu holding *About*. macOS puts *About* in the **Application menu** and has no Help menu.

**Quit**:
The menu operation that closes Repotics, listed as *Quit Repotics* in the macOS **Application menu** and *Quit* in the Linux **File menu**. The window close button follows the same unsaved-layout guard.
_Avoid_: exit

**Workspace scope**:
The kind of workspace Structurizr records in `configuration.scope`. A landscape scoped workspace maps the people and software systems of an enterprise and holds no containers, and no documentation or ADRs of a software system. A software system scoped workspace details one software system. An unscoped workspace sets no scope. Repotics renders a lone workspace of any scope, or a set: one landscape scoped workspace, where the reader lands, and the software system scoped workspaces it maps.
_Avoid_: workspace type, workspace kind, team workspace, enterprise workspace

**Workspace trail**:
The workspaces a reader crossed into from the landscape scoped workspace, in order, which the page address records as one path segment each, the slug of the software system the workspace is scoped to: `#/orders/payments/?view=Containers`. The landscape scoped workspace adds no segment, and the trail never repeats a workspace. The header's button leads back to the previous workspace on it.
_Avoid_: route (that is an edge's path), breadcrumb, workspace path

**Crossing**:
A reader's move from one workspace of a set into another in the same page, by activating an element or relationship whose activation target is a workspace. The workspace trail records each crossing.
_Avoid_: jump, workspace switch, navigation (the view drawer)

**View**:
One diagram definition in the workspace: a selection of elements and relationships with a type, a key and either a stored layout or an automatic layout. There are nine view types.
_Avoid_: diagram (that is the drawn result), page

**Mermaid diagram**:
A flowchart, entity relationship diagram or sequence diagram that Repotics draws from the Mermaid source an image view carries, styled by the source's own config and, where the source is silent, by the workspace. An image view of any other Mermaid type stays a picture. A Mermaid block in documentation becomes an image view the build adds, so it draws on the C4 page like any other.
_Avoid_: Mermaid chart, Mermaid view, Mermaid image

**Entity**:
A box in an entity relationship diagram that names one kind of thing and lists its attributes. A reader collapses it to its key attributes or expands it to all of them.
_Avoid_: table, element

**Attribute**:
One row of an entity: a type, a name, optional keys (`PK`, `FK`, `UK`) and an optional comment.
_Avoid_: column, field

**Engine**:
The part of the page that draws a view: shapes, boundaries, edges, layout and animation. Repotics draws with the diagram engine in `src/diagram.rs`.
_Avoid_: renderer, canvas library

**Diagram contract**:
The interface the toolbar, view drawer and C4 page use to drive the engine, independent of which engine is behind it.
_Avoid_: diagram API, adapter

**Island**:
A React root mounted inside the diagram target and nowhere else. The rest of the page stays vanilla TypeScript.
_Avoid_: widget, embed

**Stored layout**:
A view whose elements carry coordinates and whose relationships may carry vertices, all set by the workspace author. The engine draws it where it says and never lays it out again.
_Avoid_: manual layout, fixed positions

**Automatic layout**:
A view with no coordinates of its own, laid out at render time according to the rank direction and separations the view specifies.
_Avoid_: auto layout, graph layout

**Calculated layout**:
A stored layout edit mode computes by laying out the whole view once, the way an automatic layout would, and stores as the view's coordinates and vertices. The view stays a stored layout.
_Avoid_: auto layout, auto-layout, automatic layout (that belongs to a view), suggested layout

**Unplaced element**:
An element in a stored layout that has no coordinates of its own, which the workspace records as the origin. The engine places it next to the elements it relates to; the rest of the view stays where it is.
_Avoid_: new element, orphan, missing position

**Boundary**:
A container drawn around elements that share a parent: a software system in a container view, a container in a component view, a group, or a deployment node. The engine draws an element as a boundary when at least one of its children is in the view, and as an ordinary element otherwise; a group is always a boundary. A boundary takes its size and position from its children, never from coordinates of its own. Boundaries nest. A boundary takes no interaction: it offers no activation targets, even when the element it is drawn for has some. Under a provider style, a collapsed node draws as its element instead of as a boundary.
_Avoid_: group (one kind of boundary), cluster, subflow

**Provider style**:
A way of drawing a deployment view the way an infrastructure platform draws its own architecture diagrams, chosen per view with the view property `renderizr.style`: `aws`, `google-cloud`, `azure`, `oracle-cloud`, `kubernetes`, `openshift` or `self-hosted`. Elements draw icon-only, and each boundary takes a boundary style.
_Avoid_: theme (a theme only supplies tag styles), skin

**Boundary style**:
The look a provider style gives a deployment node's boundary for the kind of infrastructure the node stands for (a region, a network, a zone, a rack, a namespace): border, fill, corner icon and where its name sits. A node takes it from its tags or its technology.
_Avoid_: group style (a Structurizr element style on a group), group kind, provider group, theme

**Collapsed node**:
A deployment node that draws as the one element it wraps instead of as a boundary, under a provider style. The element names the node in its description line.
_Avoid_: service node, folded node

**Workspace semantics**:
Everything the workspace says about how a view should look: coordinates, tag styles, themes, shapes, routing and color schemes. The engine honors these; how it draws them is its own.
_Avoid_: pixel parity, Structurizr look

**Hosted theme**:
A Structurizr theme Renderizr keeps in `themes/` and publishes at a release tag on jsDelivr: `https://cdn.jsdelivr.net/gh/FormulaMonks/renderizr@v<version>/themes/<name>.json`. A workspace names it by that URL, so Structurizr opens the workspace too. The build reads the package's copy for any release tag, with no network. A release only adds element and relationship tags, or theme files, to the hosted themes.
_Avoid_: built-in theme, Scaffoldizr theme, default theme (that is one hosted theme)

**Drill-down**:
Following an element from the view it appears in to the view that details it: a software system to its context or container view, a container or container instance to its component view.
_Avoid_: zoom in (that is the viewport), navigation (the view drawer)

**Element link**:
The `url` an element or relationship carries in the workspace. It points to a view, a documentation section or an ADR in the same workspace, or outside it altogether. In a set, a `{workspace:N}/…` link, or an absolute URL to a `workspace.json` or `workspace.dsl` that the build follows, points into another workspace of the set; every other link resolves against the workspace that carries it. When an element offers several destinations (its link, drill-down views, its documentation), the reader chooses among them, with the link listed first.
_Avoid_: hyperlink, href

**Activation target**:
One destination that activating an element, a relationship or a Mermaid diagram's flowchart node offers the reader, by pointer or by keyboard. An element offers its element link, its drill-down views, its image views, its documentation, its ADRs and then its properties whose value is an `http(s)` URL, each destination once and never the view on screen; a relationship offers its element link and its `http(s)` properties; a flowchart node offers the link its `click` line names. An item with no activation targets is inert.
_Avoid_: hotspot, link (one target kind), activation (a sequence diagram's is an activation bar)

**Target kind**:
What an activation target leads to: a view, the documentation, the ADRs, a workspace or a link. A workspace is another workspace of the set, which opens in the same tab at the view or page the element link names, or else at its default view; a software system whose name matches a software system scoped workspace of the set leads to it even with no element link. A link is either an element link that leads outside the workspace or an `http(s)` property, and opens in a new tab.
_Avoid_: target type, link type

**Target menu**:
The menu that lists an item's activation targets at the point of activation when the item offers more than one, each labeled by view title, "Documentation", "ADRs", the workspace's name or the link's host. An item with one activation target follows it straight away.
_Avoid_: context menu, dropdown

**Indicator**:
A glyph drawn on an element, a Mermaid diagram's node or an edge's label for each target kind the item offers, so a sighted reader sees where activating it leads.
_Avoid_: badge, affordance, icon (that is the element's own image)

**Relationship**:
A connection from one element to another in the workspace, with a description, technology and tags. The engine draws it in a view as an edge.
_Avoid_: link, connector, arrow

**Edge**:
The drawn form of a relationship in one view: its route, line style, end markers and label. A Mermaid diagram draws its connections and a sequence diagram's messages as edges too.
_Avoid_: line, connector, relationship (that is the workspace concept)

**Route**:
The path an edge takes from its source to its target, set by its routing mode and its vertices, or by avoidance when it has none.
_Avoid_: path, connection

**Routing mode**:
The character of a route as the workspace names it: Direct (as straight as possible), Orthogonal (horizontal and vertical segments) or Curved (smooth).
_Avoid_: router, connector type, edge type

**Vertex**:
A point stored in the workspace that a route must pass through. The workspace author routes a relationship that has vertices.
_Avoid_: waypoint, bend point, control point

**Avoidance**:
Routing an edge without vertices so it crosses no element other than its own source and target. Avoidance ignores boundaries.
_Avoid_: obstacle routing, collision avoidance

**Edge end**:
Where an edge meets the outline of its source or target. The engine spreads the edge ends of edges without vertices that share a side of an element along that side. An edge with vertices keeps each edge end right under its nearest vertex when that vertex lies straight out from a side, and otherwise where the line from the element's center toward that vertex crosses the side; those ends never spread.
_Avoid_: port, handle, anchor, connection point

**End marker**:
The shape an edge draws where it meets its source or its target: an arrowhead, a circle, a cross or a cardinality, or none.
_Avoid_: arrowhead (as the general term), terminator, cap

**Jump-over**:
A small hop an edge draws where it crosses another edge, so the two edges do not read as a junction.
_Avoid_: hop, bridge, line jump

**Animation**:
Playing a view one step at a time. A dynamic view animates by its relationship order and a sequence diagram by its message order; a static view animates only when the workspace lists steps for it.
_Avoid_: playback, slideshow, sequence

**Step**:
One stage of an animation. In a dynamic view, every relationship sharing one order value; in a sequence diagram, one message and the notes written between it and the messages on either side of it; in a static view, one entry of the view's animation list, adding to what earlier steps revealed.
_Avoid_: frame, stage, animation step

**Perspective**:
A named question the author asks of the model, such as ownership or security, attached to elements and relationships with a description and an optional value. When the reader selects one, the view keeps the items that carry it and fades the rest, and the author's `Perspective` styles color them by their value.
_Avoid_: filter (a Structurizr filtered view), layer, lens

**Edit mode**:
The local server `renderizr edit` starts, where the author changes the layout of stored-layout views in the React Flow engine and saves it into `workspace.json` using only fields Structurizr defines. Builds stay read-only.
_Avoid_: editor, layout editor, design mode

**Edited layout**:
A view's layout fields as the author has changed them in this session, laid over its stored layout until a save writes them.
_Avoid_: overlay, draft, patch

**Canvas**:
The area a view's `dimensions` set, which frames an export and which edit mode draws behind the view.
_Avoid_: paper, page, artboard

**Export**:
A file of one view as drawn, framed by its canvas, with its title block below, that a reader saves from the toolbar or the CLI writes, to use outside Repotics.
_Avoid_: screenshot, download

**Title block**:
The band below an export's canvas that names the view and gives its description, its author, the date the workspace was last modified and the Repotics version that drew it. Only an export carries one.

_Avoid_: legend, key, metadata

**Selection**:
The elements the author has picked to move or arrange together in edit mode. A boundary is never part of it.
_Avoid_: highlight, focus (keyboard focus is another thing)

**Reference element**:
The selected element that aligning centers measures from: the first one the author selected. Aligning edges measures from the outermost element on that side instead.
_Avoid_: anchor, key object

**Selected edge**:
The one edge the author has picked in edit mode to change its routing mode or sides. It is never part of the selection.
_Avoid_: active edge, focused edge

**Marquee**:
The box the author drags across the canvas to select the elements inside it.
_Avoid_: lasso, rubber band

**Snapping**:
Moving what the author drags onto an alignment guide or the grid when it comes close.
_Avoid_: magnet

**Alignment guide**:
The dashed line edit mode draws while a dragged element or vertex lines up with another element, vertex or edge end.
_Avoid_: smart guide, snap line

**Documentation scope**:
The workspace, a software system, a container or a component, with the documentation sections and ADRs it carries. The Documentation selector's workspace entry lists the explicit sections of every documentation scope in workspace order, and its *ADRs* child lists the workspace ADRs of every documentation scope with a filter when more than one documentation scope exists. An element offers its own documentation scope, and an instance offers the one of the element it instantiates.
_Avoid_: scope (that is a workspace scope), element documentation, docs scope

**Documentation location**:
What the Documentation sidebar's top pane currently covers: either a **Workspace file** of the **Project**, that workspace entry's *ADRs* child, or a directory of the **Project**. A workspace file location lists the explicit documentation sections of that loaded **Workspace**; its *ADRs* child location lists the loaded **Workspace**'s ADRs, filtered by documentation scope when more than one scope exists. A project directory location lists the **Project document**s and **Project ADR**s directly in that directory, and those in its subdirectories too when the reader includes subfolders. A project directory is selectable when it directly contains at least one **Project document** or **Project ADR**, including `docs/adr`; directories that contain only ADRs in their descendants stay visible as structural parents and are not selectable.
_Avoid_: documentation scope (that is the model scope), folder filter, docs tree, workspace collection

**Recently visited**:
The Documentation sidebar's bottom pane, listing the documents the reader opened in the current **Project**, newest first, deduplicated and pruned when a document disappears: documentation sections, **Project document**s, workspace ADRs and **Project ADR**s together, with a **Sticky entry** above the ordinary rows for each document in a **Closable tab**. Each row shows the title with its workspace documentation scope or project path. Reopening an ordinary row loads or selects the matching **Documentation location** and document; reopening a sticky entry opens its **Closable tab**. Each **Project** has its own list.
_Avoid_: global history (it is per **Project**), recent files (those are menu entries)

**ADR**:
An architecture decision record. ADRs are either workspace ADRs carried in a loaded **Workspace**'s **Documentation scope**s or **Project ADR**s, Markdown files under the **Project** root's `docs/adr/` directory. Documentation browses both.
_Avoid_: decision, decision record

**Workspace ADR**:
An ADR that a loaded **Workspace** carries in one of its **Documentation scope**s. Documentation lists the loaded workspace's workspace ADRs under its *ADRs* child, with a documentation scope filter when the workspace carries more than one documentation scope.
_Avoid_: workspace decision, embedded ADR

**Project document**:
A Markdown file in a **Project** that the Documentation page renders. A project document under the **Project** root's `docs/adr/` directory is a **Project ADR** and appears with other documents in its directory location.
_Avoid_: loose document, external doc, workspace documentation (that is documentation a **Workspace** carries)

**Project ADR**:
A **Project document** under the **Project** root's `docs/adr/` directory, with path components matched case-insensitively and Markdown at any depth below. It appears in its directory location in Documentation with ADR row treatment and ADR header metadata.
_Avoid_: project decision record, external ADR

**Diagram card**:
The card a documentation section or ADR shows in place of a Mermaid block or an embedded view: the diagram's type, its title and a link that opens it on the C4 page. The documentation page draws no diagram.
_Avoid_: preview, thumbnail, embed

**Collapsed section**:
A block of documentation the reader opens and closes by its summary, written as GitHub's `<details>` or AsciiDoc's `[%collapsible]` block. A heading inside it opens no page and stays out of the documentation menu, and a link to that heading opens every collapsed section around it.
_Avoid_: toggle, accordion, details block

**ADR graph**:
The drawing that shows how ADRs link to one another: a dot per ADR, colored by its status, and a lane for each ADR that later ADRs link to.
_Avoid_: timeline, history graph

**Lane**:
The vertical line in the ADR graph that runs from an ADR up to the newest ADR that links to it. An ADR that supersedes or amends the lane's newest ADR continues the same lane instead of opening its own, so every stretch of a lane is a real link. A second ADR that supersedes or amends an ADR on the lane joins it from a lane of its own, with an elbow that runs down the lane to that ADR; an ADR that references it joins the lane with a short elbow.
_Avoid_: branch, track

**Branding**:
What makes the rendered site look like the author's own: the header logo with its alt text and link, the font family and the primary color. The author sets it with the workspace properties `renderizr.logo`, `renderizr.logoAlt`, `renderizr.logoHref`, `renderizr.font` and `renderizr.primaryColor`, and a flag overrides each one for a run. In a set, a workspace with no property of its own takes the landscape scoped workspace's. Renderizr skips Structurizr's `branding` block.
_Avoid_: theme (that is a Structurizr style set), skin

**Toast**:
The message at the bottom right of the page that tells the reader what the page did for them, or tells the author what went wrong: a notice that leaves after a few seconds, or an error that stays until it no longer applies or someone closes it. Every system message goes there, in built sites, in `pnpm dev` and in edit mode.
_Avoid_: snackbar, banner, bar, notification

**Runtime**:
The code and styles every page of a Renderizr version runs, the same byte for byte whatever workspace it renders. The documentation runtime is the part that renders documentation and ADRs, so a render whose workspaces have neither leaves it out.
_Avoid_: bundle, app, engine (that is what draws a view)

**Workspace payload**:
One workspace of a render as the page loads it, with its branding and its crossings: everything in a render that is specific to that workspace.
_Avoid_: workspace file, data file

**Manifest**:
The list of the files a render for a Claude artifact holds, with each file's layer, size and hash, and the Renderizr version that built its runtime. The layers are the shell (the page that loads the rest), the runtime, the documentation runtime, the workspace payloads and the branding.
_Avoid_: index, file list

### Linear integration

**Linear workspace**:
The tenant in linear.app that a **Linear connection** signs in to. Always qualified: a bare workspace is a **Workspace**.
_Avoid_: account, organization, workspace (unqualified)

**Linear project**:
A project in a **Linear workspace** that a **Project** can associate with. Always qualified: a bare project is a **Project**.
_Avoid_: project (unqualified), team

**Linear connection**:
The signed-in authorization from Repotics to one **Linear workspace**. Repotics holds one **Linear connection** at a time.
_Avoid_: Linear account, Linear login, Linear integration

**Linear project association**:
A link from a **Project** to a **Linear project**. A **Project** has zero or more **Linear project association**s.
_Avoid_: binding, mapping, Linear link

**Linear tab**:
The **Header** page tab that shows the **Linear board** and where the user manages the issues of a **Project**'s **Linear project association**s. It is present only while a **Linear connection** exists and the **Project** has at least one **Linear project association**.
_Avoid_: issues tab, Linear page, integration tab

**Issue**:
A work item in a **Linear workspace**, owned by a team that defines its workflow and optionally grouped into a **Linear project**. The **Linear tab** lists and edits the **Issue**s of a **Project**'s **Linear project association**s.
_Avoid_: ticket, task, Linear issue

**Workflow state**:
A status an **Issue** carries in its team's workflow, such as Todo or In Progress. Each team defines its own ordered set.
_Avoid_: status, column (the board's drawing of a workflow state), stage

**Linear board**:
The board in the **Linear tab** that groups **Issue**s into one column per **Workflow state**. Selecting an **Issue** opens the **Issue dialog**.
_Avoid_: Trello board, Kanban board, issue list

**Linear board cache**:
The issues and columns a **Project**'s **Linear tab** keeps from its last successful fetch so reopening the tab shows them without loading again. It does not outlive the app session and is never a source of truth: a refresh, an **Issue** change or a **Linear project association** change replaces or invalidates it.
_Avoid_: issue cache, Linear issue store

**Issue dialog**:
The in-window dialog that shows one **Issue**'s details, its read-only comments and its editable fields, with Save, Cancel and Close actions.
_Avoid_: issue modal, issue detail pane, issue panel

**Linear card**:
The card on the **Dashboard** that summarises a **Project**'s Linear integration: its **Linear connection**, its **Linear project association**s and when issues were last fetched. When the integration is not set up it shows the call to action that opens the **Linear configuration dialog**.
_Avoid_: Linear section, integration card, Linear settings card

**Linear configuration dialog**:
The in-window dialog opened from the **Linear card** where the user signs in or out, reloads the **Linear workspace**'s projects and selects the **Project**'s **Linear project association**s.
_Avoid_: configuration modal, Linear settings dialog, setup modal
