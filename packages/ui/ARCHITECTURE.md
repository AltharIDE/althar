# @althar/ui — Architecture

This package holds Althar's interface components: the primitives (buttons, menus, popovers), the thread (messages, tool calls, steps, permissions), the composer, the coordinator's cards, the board, the dock beside it, the workspace's stream, a task's outputs, and the window's chrome. The repository's [ARCHITECTURE.md](../../ARCHITECTURE.md) sets the general engineering target. This document adds what is specific to UI components. Where the code does not yet meet it, see **Gaps** at the end.

- **Owner:** Repository maintainers
- **Consumers:** the Althar desktop shell. The public site may adopt components later.
- **Dependency direction:** apps depend on this package; it depends on no app. Inside the package, see **Layers**.

## Layers

| Layer | What it holds |
| --- | --- |
| `foundations` | Tokens, icons, brand marks, project marks, Althar's light and its halftone mark, and the domain vocabularies. |
| `primitives` | General parts: buttons, menus, popovers, fields, panels, Heading, SidePanel, Skeleton (the shape of what is still being read), `Model` (a model's mark and name, and how it is reached on hover), NextStep and NextSteps (what a card offers to do: its last row, a strip the card's width), InkSwatches (the inks a project's mark can be drawn in), and Ask, which every part that asks a person shares. |
| `thread` | What appears in a conversation: turns, tool calls, steps, words selected in what an agent said (SelectedWords, its Quote), StepGraph (a task's steps as a graph: a lane for each agent, its steps as cards joined by lines, a marker where each round of work starts, on a canvas that pans and zooms), permissions (a card, a stack with Allow all, their answers in small for a call on the home, and what a rule allowed), questions, Stuck, documents, Evidence (what the task built, what a lead showed of its change working, and what it couldn't), and ReviewDraft (a review the lead drafted of someone else's pull request, posted only from the card). |
| `composer` | What writes into a conversation: Composer, DictationTray, ModelPick, PlacePick (where what is asked goes: a project, or a chat on no project) and Pickers (the composer's pickers side by side), ContextRing, Listening, Running, CommentChip and CommentCard (a comment made beside the conversation, waiting to go, and what it is on), and MarkUp (an image waiting in a composer, large, to mark with pins, boxes and arrows: the marks are data in the image's fractions, drawn into its pixels only as it is sent). |
| `coordinator` | What the coordinator shows about tasks: Issue, IssueDraft (an issue it drafted on a tracker, filed only from the card), TaskLaunch, TaskCard, TaskMark; and about automations: AutomationCard (the plan card's frame and rows, with the automation's mark: proposed, changed with what it was struck through, or kept on its page), AutomationNote (the line it folds to once on, paused or deleted) and AutomationAsk (resume it, or run it now). |
| `board` | The project's work in lanes: Board, BoardColumn, and a card or row for each lane: BoardCard (any task's card, with nothing to press) and its chips (PullChip, BranchChip, FileChips, Thumbs, Fact, Findings). |
| `dock` | What opens beside the board: Dock and a peek for each kind of card. |
| `home` | Work across every project, as the home shows it: NeedLine, ProjectList, ChatList (the person's chats on no project, under the projects), Ideas ("Ask Althar to …", over the workspace's composer), WorkTicks, SinceRow, ProjectWord, OtherWorkspaces (what waits on the person in their other workspaces, over Home); and what needs you at the edge of the screen: Island, EdgeSheet. |
| `files` | A file shown as what it is, only to look at: FileViewer (a PDF, an Office file, a notebook, a table, a picture, a film or a sound, under one bar, with before and after) and FilePanel (one beside the conversation). What reads a file is `@althar/documents`, loaded as the first one opens. |
| `outputs` | What a task made: ChangeSet (the change, in a column), WhatItMade (what it is, its pictures, what it checked, beside it), ChangeView, and NoOutputs (where its lead has looked, before it has made anything). |
| `browser` | A web page beside the conversation, or in a tab of its own (ADR-100): PagePanel (the browser's bar as a side panel's head: back, forward, reload, the address with its session's facts, Viewport, Comment, the person's browser, a tab, Close, and PageLine under it), PageFrame (the page's place, a device's in a well, and a picture of the page in its place), PageEmpty, and CommentBox (a comment written over that picture, beside the element it is on). |
| `chrome` | The window's own furniture: ProjectTabs, TitleBar, ProjectSwitcher, Finder (finding a task by what it was about, ⌘K), RoomSwitch, ProjectHeader (the top of a project's screen: a task's bar, with its mark, name, where it stands, its five views as its faces, Run and what it is made of), TaskHeader, ReachLine (what a task's lead can reach, a sentence under its header whose phrases open what they mean), TaskMenu, the questions they ask first: RemoveProject, AbandonTask, UpdateReady (a newer Althar in place, and restarting into it), PlanGauge (plan usage as a third gauge after the LoadMeter's, its PlanPeek a row per agent opening to every account and window), LoadMeter (how hard the computer works, in steps held still, and Althar's work's part of it; it opens LoadPeek, each piece of work's share), and ReportProblem (the dialog that reports a problem with Althar). |
| `setup` | What comes before a project, what sets one up, and Settings: Runtimes, AgentInstall (an agent not on this device, and downloading it), AgentsAway (the agents not on this device, a small tile each with its one way in), RepositoryPick (the repositories found, ticked into a project, and Add a folder), OtherTools (what other tools left for a project, a tile a tool that a press takes whole and its chevron opens, to pick inside), FirstConnections (a new project's card for the code host and tracker its tasks will need), RepositoryMap (a project's folders wired to where their work goes), Accounts and AccountSignIn, Connections, ConnectCard and its parts (a walk in to a code host or tracker, as a sign-in card: the ways in, a step at a time, and what the connection can do), AgentTabs (its tabs and the chosen agent's sheet, placed apart), ModelSwitches, CoAuthor, ControlCenter (modules placed in a grid of columns and rows by how much each matters, a quiet link in its foot, and as wide as what is open in it: a card for a walk in), AppVersion (which Althar this is, and its release notes, for Settings' foot), ProjectPulse (the head of a project's General: its name changed in place, half a year of its merged work in its ink, and its inks as a strip that turns), ProjectNotes (the decisions its coordinator keeps, each removed with its ×, in its settings), Instructions (the person's own instructions, in Settings and a project's settings, and InstructionsShown, those only to be read there), Preferences (the app's own: KeepAwake, OpenFilesIn, NotificationSettings, BrowserPreferences, as rows of a SettingList that sit in any frame; where Althar shows in other apps, chosen or said), EdgeMini (that place, in small), Conventions (NamingRule, TemplateSources), and the Charter, a project's rules read as sentences: each a Clause with its word in the margin, a built-in setting as an underlined RuleWord or ChoiceWord, a command as a CommandToken, and a command being added as NewCommand with its NewCommandHint. |
| `screens` | Whole screens made from the layers above: Welcome (the first run: a tour of four scenes of the real components, then the agents, the first project, its code host and a tracker, one card of steps), Launch (the window opening), DataNotMoved (an update that couldn't move the person's data: it is safe, where the copy from before is, and Report this), ProfileInUse (another Althar or the command line has the profile open: it says so and tries again), Home, NewProject (a project before it is made, in a tab of its own: its name and mark, its colour, its folders as read, what this computer has named like it, and what reading them found), ProjectRules (the Charter, with how a task ends and its accounts), ProjectRepositories, Automations (a project's automations as cards, the one that paused itself first, each with its last runs as marks) and AutomationPage (one automation's own page: where it stands, what can be done to it, its card, its limits and its runs). |

The rules between them:

- `lib` ← `foundations` ← `primitives` ← the eleven middle layers ← `screens`. A layer imports only from its own and those before it in that chain. `lib` is the helpers, which know nothing of Althar (see **Shared building blocks**); the review seal, `seal`, sits with `foundations`.
- The eleven middle layers don't import each other. Where one needs another's part inside it, it takes a slot and the consumer fills it: TaskFace's composer is a slot.
- Nothing imports `screens`. It is exported on its own entry (see **Public API**).
- `fixtures` and `storybook` serve stories and tests. Nothing else in `src` imports them, and a story may import any layer. `fixtures/world/models.ts` stands in for what a consumer owns: the demo models, runtimes, pins and default efforts.
- A screen is made of the real components, not pictures of them. Content a screen ships with, like the welcome's demo project, lives beside it, not in `fixtures`.
- Lint holds the chain. `layers.js` places every module of `src` in it, by its folder, and `althar/layers` (`lint/layers.js`) fails an import up it or from one middle layer into another, and a module it doesn't place: a new folder picks its layer. An `import type` loads nothing and may point anywhere. The imports across the middle layers that are still there are listed in `layers.js` with why; each is paid off by moving what both need down a layer.

### Where a file goes

`layers.js` is the kit's structure table too, and `althar/structure` and `althar/file-names` hold it ([How the code is laid out](../../docs/decisions/foundations.md#how-the-code-is-laid-out)):

- **`src/`'s root holds `opening.ts` alone**, the opening's drawing parts, on its own entry. Every other module is in a layer's folder.
- **A component's folder keeps its name in PascalCase**, after the component it holds (`TaskCard/`) or the family it holds (`ClearChat/`, `TaskPreviews/`); every other folder is camelCase. Its stories, styles and `.tsx` tests take the component's name.
- **`lib/` is in three folders by what a helper is about:** `lib/motion/` (reduced motion, springs, lists and sizes that move, arrivals, pacing a stream), `lib/code/` (code and commands as text: colours worked out off the thread, chunks, a command at a glance, where a path gives way) and `lib/dom/` (a component's plumbing: controlled state, root props, class names, focus, overlays, the theme, rhythm, the box that scrolls something, a thread that follows its end over its virtual list), beside the vendored `lib/qrcodegen/`.
- **`fixtures/` is in five by what the demo shows:** `world/` (Kestrel and its task, the partner dashboard its shots draw, the demo models, the projects' marks), `thread/`, `work/`, `home/` and `setup/`. `storybook/` holds Storybook's own pages (`Introduction.mdx`, `Principles.mdx`) and frames.
- **Tests mirror the folders of what they test** (`tests/thread/Markdown/`); a test of several areas at once, and the story runners, stay at the root of `tests/`.

## Principles

### Components are presentational and composable from outside

A component renders what it is given and reports what happened. It does not fetch, persist, subscribe to app stores, or know which project, task, or model catalogue it is in.

- **Data comes in as props, already resolved.** A component takes a `ModelInfo`, not a model id it then looks up in a registry. Lists, counts and names are props. The same goes for how something is drawn: `Model`, `Listening` and `Arrived` take a `Brand`, not a lab or a source kind that they would map to a mark themselves.
- **Data never lives in a component file.** Drawings, lookup tables and registries each get their own module: brand drawings in `foundations/brands/brands.ts`, which lab or source takes which mark in `foundations/brands/resolve.ts`, and the icon table in `foundations/Icon/icons.ts`. A component file holds the component, its props, and its `text`. The consumer, or a fixture standing in for it, calls the lookups and passes the result down.
- **Effects go out as callbacks.** Examples are `onSelect`, `onAnswer`, `onStop` and `onTogglePin`. Nothing inside writes to storage or calls a service.
- **Local UI state is fine, and replaceable.** Examples are whether a fold is open, which option is highlighted, or a draft in a field. Where a parent may need to drive that state, offer the controlled pair (`open` / `onOpenChange`) alongside an uncontrolled default (`defaultOpen`). `useControlled` (`src/lib/dom/controlled.ts`) does the wiring, and everything that folds takes the `Disclosable` props and uses `useDisclosure`.
- **The root takes what its element takes.** A component spreads the rest of its props, `ref` included, onto its root element, typed with `RootProps<'element', OwnProps>` (`src/lib/dom/props.ts`). A consumer can add an id, a data attribute, a handler or a ref without the component growing a prop for it.
- **No dead controls.** A button whose action belongs to the consumer, like Quote, Open in the editor, Undo, or Connect a runtime, renders only when its callback is given. A component never shows a control that does nothing. Where there is nothing to open, what would have been a link or a button is plain text.
- **Answers go out at once, and the consumer keeps them.** Something that asks (a permission, a question, a proposal) calls back as soon as it is answered, can be driven with `answer` / `defaultAnswer`, and offers Undo only through `onUndo`. Any motion as it folds away is the component's own and never delays the callback.
- **Slow work has its states.** When an action goes out to the consumer and may take time or fail, the component takes a pending flag (`accepting`, `recording`, `creating`) and an `error` to show. It does not guess at either.
- **Say what is wrong rather than disable.** A submit button stays pressable. Pressed with something missing, it says what, beside the field, and focus goes to the field.
- **Build on what exists.** Where a primitive or another component already does the job, use it and compose from it. Don't draw it again in the component's own markup and CSS. A component styles what it uses only to place it in its context. If the existing piece doesn't quite fit, extend it rather than copying it.
- **Composition over configuration.** Prefer `children` and slots (`above`, `trigger`, `card`) to growing lists of flags. For example, the Composer does not know about models: its `picker` and `meter` slots take a ModelPick and a ContextRing, which the consumer wires to its own state. A component that needs a new variant for one caller usually needs a slot instead.
- **Context only for host services.** Examples are opening a document, an image (with the set it belongs to, which the Lightbox moves through) or a step's thread beside the thread (`ThreadShellProvider`). Every service is optional, and a control that needs one is left out when the host has not given it, so every component renders alone in a story.

### No raw strings inside components

Every word a component shows or announces, including accessible names and live-region text, comes from the parent. There are two routes, in order of preference:

1. **A prop**, when the text is content: a message body, a title, a command.
2. **A `text` prop with English defaults**, when the text is the component's own copy. Examples are "Copy", "Worked for 12m", "Stop listening to PR 1206" and "Needs your permission".

Each component with its own copy exports its shape and its defaults, and interpolations are functions:

```ts
export interface WorkedForText { took: (duration: string) => string }
export const workedForText: WorkedForText = { took: (d) => `Worked for ${d}` }

export function WorkedFor({ text, ...props }: WorkedForProps) {
  const t = { ...workedForText, ...text }
}
```

The prop named `text` is always the component's copy. Content that happens to be text gets another name: `content` for streamed prose, `value` for what CopyButton copies, `question`, `label`.

The defaults' words come from `@althar/words` (`words.kit.<area>.<component>`), in the language in use, so a translation is a locale there and changes no component; a component's own words are never written in it (`althar/worded`). A consumer passes `text` only to say something differently in one place.

The same holds for formatting: dates, durations, counts and file sizes arrive formatted.

### Types: enums for vocabularies, unions for looks

- **Domain vocabularies are string `enum`s,** in `src/foundations/vocabulary.ts`: `ToolKind`, `ToolState`, `StepState`, `TaskStatus`, `PermissionPolicy` and the like. String values keep data and stories readable.
- **Where a protocol has a vocabulary, ours covers all of it.** `ToolKind` has every ACP tool kind, and `ToolState` adds Declined and Cancelled to ACP's statuses.
- **Open-ended sets stay strings.** A runtime id is one, because consumers add runtimes.
- **A vocabulary offered as a choice in more than one place has its words once,** in `src/foundations/vocabularyText.ts`, so a setting reads the same wherever it is changed.
- **So do where a task stands and the board's lanes,** `taskStatusText` and `boardLaneText` there, so a task reads the same on every card. A card that says one differently spreads the table and passes its word by a name, with why; lint refuses one written out anywhere else (`althar/status-words`, `lint/words.js`).
- **Visual options stay string-literal unions:** `variant`, `tone`, `size`, `placement`, `align`. They read naturally in JSX (`variant="signal"`), and are the component's own business.
- **Branch on a vocabulary with an exhaustive `switch`,** ending in `default: return unreachable(value)`, so a new member fails the build wherever it isn't handled. No chained ternaries, and no lookup tables whose keys can drift from the type.
- **A `Record<Enum, …>` is fine for a pure table** where the compiler checks every key, like per-state copy in a `text` object.
- **Data whose fields depend on its kind is a discriminated union,** so each kind carries exactly what it needs and nothing can be half set: a runtime's state, a graph change's cause, a diff line.
- **Items in a list carry an `id`,** which is their key. Labels and names are not keys: two can match.
- The repository's rules apply unchanged: strict mode, no `any`, no non-null assertions, no unchecked casts.

### Styling: CSS Modules and tokens

- **One folder per component,** holding `Component.tsx`, `Component.module.css` and `Component.stories.tsx`. A small family that is always used together, like `Menu`, `MenuItem` and `MenuRadioGroup`, may share a folder.
- **Global CSS is only tokens and a zero-specificity base** (`src/styles`). The base's resets and focus ring are wrapped in `:where()`, so any module rule wins. There are no global class names, apart from `ch-root`, which carries type into portals and the top layer.
- **Colour is semantic, and each colour has one meaning:**
  - cobalt `--live` is work in motion
  - violet `--signal` is a decision that waits on a person
  - green is only for additions and merges
  - `--danger` is only for deletions and failures
  - source colours, like `--linear`, are only for that source's mark
  - a project's mark is drawn in its own inks, `--mark-*`, the same in every theme; its `--project-*` ink is for its swatch and the wash of its page
- **Two themes, one set of names** (ADR-055). `tokens.css` is light; `dark.css` sets every colour token again under the root's `data-theme="dark"`, in the same order, but for the few that are the same in every theme (what is dark anyway, a project's mark). A component names roles, never a theme: a hover on a sheet is `--hover-paper`, a small fill that holds words `--chip`, a recess `--well`, the ink as a fill `--ink-fill`, violet that carries words `--signal-fill`. Each role is a page shade on paper and a lighter wash on dark, where a step down from the sheet reads as a hole. A part that only looks different at night reads `var(--part, its light look)`, and `dark.css` alone sets `--part`. No module mentions `data-theme`; `tests/tokens.test.ts` holds the set full, the parts on their fallbacks, and what carries meaning at WCAG AA on dark. A canvas reads tokens once, so it draws again on `useTheme()` (`src/lib/dom/theme.ts`). Storybook's toolbar switches Light and Dark.
- Visual rules from the product voice apply. There are no side stripes, coloured shadows or badge pills, and there is no selling copy.
- **Text meets contrast.** `--t-4` is for disabled text and decoration, never for information.
- **Spacing between parts belongs to the layout, not the parts.** A part never sets its own top margin in a thread. Its root carries `data-rhythm` (the `Rhythm` enum in `src/lib/dom/rhythm.ts`), and `Thread` and `Turn` space parts from it:
  - a new turn is 30px from the last, and parts inside a turn are 14px apart
  - steps stack 12px apart; a steer, graph change or allowed line sits 8px from its step
  - graph changes, runs of tools, snippets and external calls stack tight
  - your consecutive messages are 6px apart
  - a closed fold is followed at 8px

  The layout rules use `> :not(:first-child)` rather than `> * + *`, so their specificity (0,2,0) beats a part's own margin reset whatever order the modules load in. A host that places parts outside a Thread wraps them in one.
- **Stacking has four levels,** as tokens: `--z-float` for what floats over the page, `--z-dialog` for a modal and its scrim, `--z-popover` for what a modal opens, and `--z-tip` for what that opens. Nothing uses a raw z-index above 3; small values only order siblings inside one component.

### Behaviour: Radix primitives, our look

Widgets with real behaviour are built on Radix primitives (`radix-ui`), styled through the module classes on their parts. Radix brings keyboard handling, focus management, dismissal, and positioning that stays on screen.

| Radix primitive | Ours |
| --- | --- |
| Popover | Popover, ControlCenter |
| DropdownMenu | Menu, TaskMenu |
| Tooltip | HoverCard, and Tooltip for a name or a shortcut that only shows on hover. Both open for keyboard focus too. |
| Dialog | Dialog (a short question: RemoveProject, AbandonTask; or pages of its own, with a way back before its title that Escape takes first; `tall` for a longer form, ReportProblem, whose buttons stay in sight as it scrolls), ModelBrowser, Finder (a combobox over a listbox, as a searchable Select's), Usage (the plan windows of every account), Lightbox. The title sits in `VisuallyHidden` when it isn't shown. |
| (none) | SidePanel, which is ours: see below. |
| Select | Select (`position="popper"`) |
| RadioGroup | Segmented, Choices, ModelPick's list, ModelBrowser's filters, ProjectPulse's strip of inks |
| Checkbox | CheckList |
| Tabs | AgentTabs |
| Collapsible | Disclosure / Fold. Content is force-mounted so it can animate, and `inert` while closed. |
| Accordion | SubAgents |
| Toggle | The pin in ModelBrowser |
| VisuallyHidden | VisuallyHidden |

Plain semantic elements stay plain. A button is a `<button>`, and a list is a `<ul>`.

**SidePanel** is not modal. It sits beside the thread or the board, takes focus when it opens, and gives it back when it closes. One that steps through pages of its own, as a walk in does, has a way back first in its head.

**Escape goes to the innermost thing first.** Radix hears Escape on the document before anything inside can stop it, so a Popover takes `onEscapeKeyDown` to let something inside go first, and a field marked `data-own-escape` gets the same without a handler. SidePanel hears Escape last.

### Icons and marks

- **Icons are Iconoir** (`iconoir-react`, MIT). They are named by what they mean in Althar (`work`, `after`, `corner`), not by their drawing. `Icon` sets a stroke width that holds up at 11–14px.
- **Marks are brands, drawn in ink.** `BrandMark` draws a `Brand` from `foundations/brands/brands.ts`. That file is generated from Lobe Icons (MIT) and Simple Icons (CC0). Brand colour is not used, apart from Linear's issue card.
- **A project's mark is generated, never chosen from pictures.** `ProjectMark` draws a composition from a seed that survives renaming, in one of the project inks, so every project has a mark from the moment it exists.

### Shared building blocks

A pattern that appears in two components becomes one part, so the two cannot drift. The parts:

| Part | What it is | Used by |
| --- | --- | --- |
| Ask (`AskCard`, `AskFoot`, `AskAnswered`, `AskNote`) | A card that waits on a person, and the line it folds to once answered | Permission, GraphProposal, Question, Stuck |
| SidePanel | What opens beside a thread or the board | DocPanel, Dock |
| TaskGlyph | Where a task stands, as a glyph | TaskCard, WorkCard, TaskHeader, WorkPeek |
| FileChanges, Delta, DiffStat | Files a change touched, with lines added and removed | ChangeSet, AcceptPeek, and a tool call's meta |
| Checks | A change's checks and reviews | ChangeSet, AcceptPeek |
| NoteForm | A one-line note sent with an action | AcceptPeek, Review, Stuck |
| Field, FieldArea | One line of text to type, or several | NoteForm, IssueDraft, ReportProblem, and every other typed answer |
| Panel, FormRow | A sheet of settings, and its label-beside-control rows (FormRow also names the control inside it) | Welcome; Select, Choices, Segmented and CheckList take their names from FormRow |
| KeyValues | A small definition list | External, GraphProposal |
| StepRow | A step's row, its track and its thread link | Step, Review |
| StepTrack | A task's steps as a row of bars | TaskCard, WorkCard, BoardCard, TaskHeader |
| GraphMark | A step's mark, by where it stands | GraphStrip, StepGraph |
| Chips (PullChip, BranchChip, FileChips, Thumbs, Fact, Findings) | What a board card holds under its title: a card in the card, and one fact | BoardCard, AcceptCard |
| Heading | A heading at the level the consumer gives | everything with a title |
| Markdown | Markdown drawn as our own elements, never as HTML; its tables are the kit's Table | Document, DocPanel, FileArtifact |
| ImageView | A picture at its src or its smaller copy, decoded lazily in a box that keeps its shape, saying when it couldn't be shown | Shots, Lightbox |

The helpers, in `src/lib`:

- `useControlled`: a value a parent may drive, or leave to the component.
- `useOnScreen`: a clock that runs only while someone can see it.
- `useStickToBottom`: a thread that follows new content until you scroll away.
- `usePacedText`: text an agent is still writing, shown at an even pace on the screen's frames, a whole word at a time (ADR-099); `Markdown` fades each stretch in as it shows (`thread/Markdown/fresh.tsx`).
- `useRefocus`: focus back on the button a form replaced, when the form closes.
- `useDragOver`: files held over a part of the page and dropped on it: folders, for the first screen, a new project and a project's repositories; files and folders, for the composer.
- `safeHref`: the one test for whether an address becomes a link.

### Accessibility is part of the component

The target is WCAG 2.2 AA, per the root document. In a component that means:

- Semantic elements first; ARIA only where HTML has no equivalent.
- Every control has an accessible name. The visible label is part of that name (WCAG 2.5.3).
- There is full keyboard operation, and focus is visible and returns sensibly: Escape sends it back to the trigger.
- Motion respects `prefers-reduced-motion`.
- Live changes are announced politely: arrivals, copy confirmation, and streaming completion via `aria-busy`. Something that counts down is announced once, not every tick.
- Focus is never lost. When an answer folds a card into its answered line, focus moves to the line. When a form that replaced a button closes, focus goes back to the button.
- Keyboard shortcuts listen inside the component, never on the window, so they cannot take keys from the rest of the page.
- A name or shortcut that only shows on hover is a Tooltip, never a `title` attribute.
- A component that titles itself takes `headingLevel`, because the outline belongs to the page it sits in.
- Links go out only to http and https addresses, open in a new tab, and say so. Anything else is shown as text.
- No interactive element sits inside another.

### Every component has stories, and every state is one

- **Storybook is the component catalogue.** Every exported component has a `*.stories.tsx` beside it.
- **Every state someone will meet is a story:** rest, hover, focus, pressed, disabled, busy, selected, open, empty, error, long content, and at the viewport edge. Every stories file ends with an `AllStates` story that lays them out in the `States` grid (`src/storybook/States.tsx`). Interaction states are forced with `storybook-addon-pseudo-states`: a cell's `force` sets the whole cell, and `statesOn({ hover, focus, pressed })` puts the state on one part of the component, such as a single option of a radio group.
- **Behaviour is specified in `play` functions,** for example that Escape returns focus, arrows move, or Enter submits. Those play functions also run as tests.
- The accessibility addon runs on every story with `test: 'error'`.
- Stories use the shared demo world in `src/fixtures` (one project, one task), so components are seen together as they will be used.

## Public API

- Each area under **Layers** is an entry of its own, from its folder's `index.ts`: `@althar/ui/foundations`, `@althar/ui/primitives`, `@althar/ui/thread`, `@althar/ui/composer`, `@althar/ui/coordinator`, `@althar/ui/board`, `@althar/ui/dock`, `@althar/ui/home`, `@althar/ui/files`, `@althar/ui/outputs`, `@althar/ui/browser`, `@althar/ui/chrome` and `@althar/ui/setup`. Each exports its components, their prop and `text` types, their default `text`, and its enums. A consumer imports a name from the entry of the area that makes it.
- A new part is exported from its area's `index.ts`, never from a file that gathers areas: there is no entry for the whole kit. One barrel every new part edited was where two parts in flight met.
- `@althar/ui/screens` exports the whole screens, from `src/screens/index.ts`. They are one product's compositions, kept apart from the parts so the parts' surface stays general.
- `@althar/ui/lib` exports the helpers a consumer uses too, from `src/lib/index.ts`: a thread that follows its end and its virtual list, text paced as it streams, a command at a glance, list motion, the kit's timings and a title as it is typed.
- `@althar/ui/device` (what the system is called, `foundations/device.ts`) and `@althar/ui/seal` (the review seal, `seal/seal.ts`) load no styles, so code that runs without a page can import them: an end-to-end spec, the site's worker.
- `@althar/ui/terminal` exports a terminal as the window draws it, from `chrome/TerminalView/index.ts`, apart from the chrome's entry: it needs a page to load in.
- `@althar/ui/opening` exports the opening's drawing parts, from `src/opening.ts`: the light's columns, the mark's halftone and the launch's timeline. It serves a page that opens the way the window does, such as the site's first screen, and draws them itself.
- `@althar/ui/styles.css` provides the tokens, light and dark, and the base. The consumer imports it once and wraps its UI in `.ch-root`. It is light until the consumer sets `data-theme="dark"` on the root element.
- Anything not exported from an entry is internal. Until there is a second consumer, the API may change without a deprecation period; after that, breaking changes need an ADR.

## Checks

- `bun run check`: type-aware lint, format and type checks (`vp check`). Lint and format settings are in the repository root's `vite.config.ts` and apply to every workspace. A pre-commit hook (`.vite-hooks/pre-commit`, installed by `prepare`) runs `vp staged`, which fixes and checks the staged files.
- `bun run test:coverage`: Vitest in jsdom. It renders every story through `composeStories` and runs their `play` functions (`tests/stories.*.test.tsx`, over `tests/stories.ts`). Unit tests beside it cover what a play cannot reach: every Permission answer, the ModelBrowser keyboard, stream pacing, the pixel field and the thread's scroll. The gate is 90% lines and branches over `src/**`, excluding stories and fixtures.
- `bun run storybook` runs the catalogue with the accessibility addon. `bun run build` builds the static Storybook.

## Gaps

These are known departures from the principles above, with the way back:

- **Imports across the middle layers.** `outputs` draws what a task made with the thread's Markdown, Diff, Lightbox and Checked, as do a project's notes in `setup`, and `files` a notebook's cells and a table's rows with the thread's Markdown, CodeLines and Table; `setup` draws a computer's load with the chrome's LoadMeter parts; the composer's ContextRing and MergingPill take words from `outputs` and `thread`; and the thread's CheckoutAsk and ArtifactHead take a board card's FileChips and the chrome's TitleBar and BackCrumb. They are the exceptions in `layers.js`. The way back is to move what both use into `primitives` or `foundations`, or to give the part a slot.

- **Plays that need a browser.** Testing Library in jsdom does not know `inert`, and cannot click a label that forwards a pointer event. Those plays run in Storybook only; `BROWSER_ONLY` in `tests/stories.ts` lists them.
- **The marks generator is not in the repository.** `brands.ts` says to regenerate rather than edit by hand, but the script that writes it lives outside the repo. It should move to `packages/ui/scripts/marks` as a Bun script that reads `simple-icons` and `@lobehub/icons-static-svg`.
- **Accessibility lint warnings.** `vp check` warns about some deliberate patterns: forms and panels that listen for their own keys (number keys, Escape), focusable scroll regions and StepGraph's canvas, which moves from its own arrow keys, a `role="status"` where the rule prefers `<output>`, `role="group"` on a group that is not a form's fieldset, and the combobox of a searchable Select and of the Finder, whose options the field reaches by `aria-activedescendant` rather than focus. Each one has been reviewed. The warnings stay visible rather than being disabled.
- **Code colouring is built in only for TypeScript and JavaScript.** Other languages show plain unless the consumer passes a highlighter to CodeBlock. A real grammar-based highlighter belongs to the consumer until one is chosen for the package.
- **Images in markdown are shown as their words.** Markdown does not fetch images from a message; a consumer that wants them has no way in yet.
