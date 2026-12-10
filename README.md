<p>
  <a href="https://althar.ai">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="brand/export/banner/readme-header-ink.png" />
      <img src="brand/export/banner/readme-header.png" width="100%" alt="Althar. Building software has never felt so fast. Open source, with the agents you already pay for." />
    </picture>
  </a>
</p>

<p align="center">
  <b>The IDE for people with taste.</b><br />
  For engineers and design engineers who care how their tools look and feel, and want something pretty they actually enjoy coding in.
</p>

<p align="center">
  <a href="https://github.com/AltharIDE/althar/releases/latest"><b>Download</b></a> ·
  <a href="https://althar.ai"><b>Website</b></a> ·
  <a href="#get-started"><b>Get started</b></a> ·
  <a href="#where-althar-is-today"><b>Where it stands</b></a> ·
  <a href="CONTRIBUTING.md"><b>Contributing</b></a>
</p>

<p align="center">
  <sub>Open source · Your own agents and plans · Runs on your computer · macOS, Windows, and Linux</sub>
</p>

<br />

<img src="brand/export/screenshots/framed/project-home.jpg" width="100%" alt="A project's home: you ask for a fix to the VAT rate on EU invoices and the coordinator answers with a plan, one agent implementing and another reviewing, starting on its own. Beside it, the board: what's up next, what's running, and what needs you." />

## Why Althar

Most agent tools feel like vibe-coded slop, a wall of terminals, or a casino website. Once you run several agents at once, context switching takes over and you turn into a meat proxy passing messages, diffs, and review notes between chats.

Althar is a calm, polished place to direct and code with agents.

- **A polished experience that doesn't feel like slop.** Warm, quiet, and instant, with clear typography, real contrast, and room to breathe. No thread sidebars, noisy chrome, or casino-like clutter ([`DESIGN.md`](DESIGN.md)).
- **Not a meat proxy.** Tell the project's coordinator what you want. It knows your repositories, rules, and past decisions, breaks the work into tasks, picks lead agents, has a model from another lab review their changes, and brings back finished work with proof.
- **Easy to move between all the chats.** Every conversation, aside, and task lives on one calm board. Jump across chats, plans, diffs, canvases, and live browser previews without losing your place, draft, or scroll position.
- **Respects your attention.** Agents work without asking permission for routine commands. Althar pulls you in only when a call is genuinely yours or an action cannot be undone, surfaced cleanly in **Needs you** or a quiet menu-bar island.

## Who it's for

- **Engineers and design engineers who care how their tools look.** You stare at your workspace all day. You want a fast, thoughtfully crafted environment you genuinely enjoy coding in.
- **People new to multi-agent tools.** Whether you use Claude Code in a terminal today or work across repositories at a big company, Althar runs on the subscriptions and keys you already have, with no workflows or agent swarms to wire up first.
- **People already using Orca, T3 Code, or Paradev.** If you use Orca, T3 Code, Paradev, or Conductor and want a calmer experience, cross-lab code review, and a coordinator so you aren't ferrying context between threads yourself, Althar reads your existing worktrees, setup configs (`orca.yaml`, `t3.json`, `.paradev/config.toml`, `conductor.json`), and Claude Code or Codex conversations straight from disk, read-only, so moving over picks up right where you left off.

## Features

<table>
  <tr>
    <td width="36%" valign="middle">

### Coordinator, not message-passing

Tell it what you want, as you would a teammate. It knows your repositories, rules, and past decisions, splits the work into tasks, picks an agent and a model to lead each, and starts them without you copying context between chats.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/coordinator-dark.gif" />
        <img src="brand/export/reels/coordinator.gif" width="100%" alt="A plan the coordinator drew for a fix to the VAT rate on EU invoices: Opus 5 leads, Codex reviews, and it ends as a draft pull request. Opening the reviewer's menu shows the other models to pick, before it starts on its own in 23 seconds." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Review by another lab

A model from another lab checks each task's work: Claude's by GPT, or GPT's by Claude, guided by your repository's `REVIEW.md`. The lead fixes each finding or sets it aside with its reason, and you decide what merges. Review is optional.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/review-dark.gif" />
        <img src="brand/export/reels/review.gif" width="100%" alt="A review settled: its findings, by severity and file, from two reviewers, each fixed by the lead in the second round or set aside with its reason, folding away and opening again." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Easy to move between chats

Up next, running, needs you, settled: every task and chat in the project, whichever lab's agent has it. Move smoothly between conversations, quick asides, and active tasks on one board instead of hunting through a crowded sidebar, and inspect finished work in **Needs you** with its diff, checks, and screenshots.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/board-dark.gif" />
        <img src="brand/export/reels/board.gif" width="100%" alt="A project's board with its four lanes: up next, running, needs you and settled. Collapsing up next gives the settled lane its room." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Switch plans mid-task

Althar runs the agents under your own sign-ins. When one plan runs out of usage, another account or model you're signed in to carries on, on the same thread and the same branch, unless the project keeps to its first.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/usage-dark.gif" />
        <img src="brand/export/reels/usage.gif" width="100%" alt="A task out of usage: Claude Code reached its limit, and the menu offers to continue the step with Codex, on either of its accounts, or with Gemini, which is then moved to." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Scales across workers <sup><kbd>in progress</kbd></sup>

Add Linux machines of yours as workers, and your tasks' agents, setup scripts, tests, and dev servers run there instead of taxing your laptop, returning their work as commits. In early access today as we scale Althar to run a lot of agents at once.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/workers-dark.gif" />
        <img src="brand/export/reels/workers.gif" width="100%" alt="Settings, Computers: this Mac and four Linux workers, at work, free, full and offline. The one at work opens to its task and what it has free." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Automations

Work that starts itself at set times or every hour, such as a review of each new pull request. It runs on your computer while Althar is open, once you turn it on.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/automations-dark.gif" />
        <img src="brand/export/reels/automations.gif" width="100%" alt="An automation, Morning review, with its schedule and what each run ends in: a review of each new pull request." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Skills, set up once

Add a skill once, and Claude Code, Codex, and OpenCode all get it, in the roles and projects you pick. MCP servers work the same way.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/skills-dark.gif" />
        <img src="brand/export/reels/skills.gif" width="100%" alt="A skill opened in place: where it comes from, who gets it (leads, reviewers, the coordinator), its projects and the agents that have it." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Canvases

Leads draw pages, mockups, and diagrams side by side. Comment on a version, and the next one answers it.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/canvas-dark.gif" />
        <img src="brand/export/reels/canvas.gif" width="100%" alt="A diagram a lead drew on the canvas, with a comment typed on it and added to the message." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Voice

Dictate to the coordinator or any task, transcribed locally on your computer.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/dictation-dark.gif" />
        <img src="brand/export/reels/dictation.gif" width="100%" alt="Dictating to a lead: the voice as bars, and the words arriving in the field as they're said." />
      </picture>
    </td>
  </tr>
  <tr>
    <td width="36%" valign="middle">

### Respects your attention

Round the notch or in the menu bar on a Mac, in the tray on Windows and Linux: Althar stays quiet while agents work and surfaces only when a call needs you, so you can answer a permission or open a pull request without leaving what you're in.

</td>
    <td width="64%" valign="middle">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="brand/export/reels/island-dark.gif" />
        <img src="brand/export/reels/island.gif" width="100%" alt="The island round the notch: two calls wait, and pointing at it drops it open to answer one." />
      </picture>
    </td>
  </tr>
</table>

**Also in the box:**

- **Isolated worktrees.** Each task gets a worktree of its own, so no two agents work in the same files. Each lead settles its own conflicts; only the odd one needs you.
- **Bring your existing work in.** Moving from Orca, T3 Code, Paradev, or Conductor brings over your worktrees, setup configs, and Claude Code or Codex histories without touching those tools' files.
- **See it running.** Run the project from the window, with no agent. The page a task builds opens beside it in a browser session of its own, and the lead tries its work and captures screenshots there.
- **A task as a graph.** A lane for each agent and a card for each step, round after round until the review passes.
- **Review pull requests.** Paste a pull request's link and ask: a lead reads a copy of it, runs nothing of it, and drafts a review you post in one press.
- **Presets.** Start work as a chat, a prototype, a small change, a full change, or a pull request review, and change any part of it later, such as its reviewer or how it ends, by saying so.
- **Your tracker.** Issues come in from Linear, Jira, Trello, ClickUp, or GitHub; pull requests go out to GitHub, GitLab, or Bitbucket.
- **Merge line.** Pull requests merge one at a time, in the order you asked, or through the host's own merge queue.
- **Asks only before what can't be undone.** Agents work without asking about each command; a force push, a release, or a push to the default branch waits for you. Your project's rules can ask about more.

## Where Althar is today

Running many agents at once creates an industry-wide challenge, not only ours. **Many agents means a lot of context switching.** How do you stay on top of parallel work without losing the plot or drowning in notifications?

Here is an honest look at what is solid today, what is in progress, and where we still have work to do.

- **Scaling to run a lot of agents at once (in progress).** Locally, Althar handles up to ten isolated tasks at a time before builds and dev servers tax a single laptop. Linux workers (in early access) and pooled remote hosts ([ADR-103](docs/decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)) are actively in progress so you can run a much larger fleet of agents concurrently.
- **Mobile app (in progress).** An iOS and Android companion app for checking on running agents, reviewing outputs, and answering attention requests away from your desk is in beta and not in the stores yet.
- **Respecting your attention (active focus).** Irreversible-only prompts, the **Needs you** lane, and the menu-bar island cut out routine chatter, and we are actively refining *when* and *how* Althar pulls you in as concurrency grows.
- **Evidence review (pretty good, could be better).** Tasks return with cross-lab code reviews, diffs, checks, and screenshot or GIF galleries that can sync to pull requests. Making visual and behavioral verification tighter, faster to scan, and harder to fool is an active priority.
- **Triage (blind spot).** Althar connects to Linear, Jira, Trello, ClickUp, and GitHub to pull issues into tasks, but incoming triage (sorting, deduplicating, prioritizing, and shaping a backlog of issues, bug reports, and agent follow-ups before work starts) is still a real blind spot.

## Bring the agents you already pay for

Althar runs each one under your own sign-in: your Claude plan, your ChatGPT plan, your Copilot seat, or your API keys. No new account, no new bill, and nothing of ours between you and the model.

Switch labs whenever you like: your projects, their history, and their decisions stay with you, on your computer.

The agents below are built in. Soon, other agents that speak the [Agent Client Protocol](https://agentclientprotocol.com) will join from Settings too.

<table>
  <tr>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/claude-code-dark.svg" />
        <img src=".github/readme/agents/claude-code.svg" width="48" alt="" />
      </picture><br />
      <b>Claude Code</b><br />
      Claude Pro, Max, Team, or Enterprise, or an API key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/codex-dark.svg" />
        <img src=".github/readme/agents/codex.svg" width="48" alt="" />
      </picture><br />
      <b>Codex</b><br />
      ChatGPT Plus, Pro, Business, or Enterprise, or an API key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/copilot-dark.svg" />
        <img src=".github/readme/agents/copilot.svg" width="48" alt="" />
      </picture><br />
      <b>GitHub Copilot</b><br />
      Copilot Pro, Pro+, Business, or Enterprise
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/opencode-dark.svg" />
        <img src=".github/readme/agents/opencode.svg" width="48" alt="" />
      </picture><br />
      <b>OpenCode</b><br />
      Any API key, or a local model
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/junie-dark.svg" />
        <img src=".github/readme/agents/junie.svg" width="48" alt="" />
      </picture><br />
      <b>Junie</b><br />
      JetBrains AI Pro or Ultimate, or a Junie key
    </td>
  </tr>
  <tr>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/grok-dark.svg" />
        <img src=".github/readme/agents/grok.svg" width="48" alt="" />
      </picture><br />
      <b>Grok Build</b><br />
      SuperGrok or X Premium+, or an xAI key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/kimi-dark.svg" />
        <img src=".github/readme/agents/kimi.svg" width="48" alt="" />
      </picture><br />
      <b>Kimi Code</b><br />
      A Kimi Code membership
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/mistral-vibe-dark.svg" />
        <img src=".github/readme/agents/mistral-vibe.svg" width="48" alt="" />
      </picture><br />
      <b>Mistral Vibe</b><br />
      Le Chat Pro or Team, or a Mistral key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/qwen-code-dark.svg" />
        <img src=".github/readme/agents/qwen-code.svg" width="48" alt="" />
      </picture><br />
      <b>Qwen Code</b><br />
      Alibaba Cloud Coding Plan, or any API key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/antigravity-dark.svg" />
        <img src=".github/readme/agents/antigravity.svg" width="48" alt="" />
      </picture><br />
      <b>Google Antigravity</b><br />
      A Google account, signed in inside Althar
    </td>
  </tr>
  <tr>
    <td colspan="5" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/on-the-way-dark.svg" />
        <img src=".github/readme/agents/on-the-way.svg" width="72" alt="Cursor and Gemini CLI" />
      </picture><br />
      <b>More on the way</b><br />
      Other ACP agents, from the ACP registry, such as Cursor, Gemini CLI, or Goose, or your own command, once each passes a check that it asks before it acts (<a href="docs/decisions/agents.md#which-agents-join">which, and why</a>)
    </td>
  </tr>
</table>

## How it compares

<table>
  <tr>
    <th align="left" width="26%">If you use</th>
    <th align="left" width="30%">Such as</th>
    <th align="left" width="44%">Althar is</th>
  </tr>
  <tr>
    <td valign="top">An agent workspace or chat app</td>
    <td valign="top">
      <img src=".github/readme/compare/t3code.png" width="20" height="20" alt="" /> T3 Code<br />
      Orca<br />
      Paradev<br />
      <img src=".github/readme/compare/conductor.png" width="20" height="20" alt="" /> Conductor
    </td>
    <td valign="top">A calm board and a coordinator that splits work into reviewed tasks so you aren't a meat proxy passing messages between chats, with one-click import for your existing worktrees and threads.</td>
  </tr>
  <tr>
    <td valign="top">A terminal agent or multiplexer</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/claude-dark.svg" /><img src=".github/readme/compare/claude.svg" width="20" height="20" alt="" /></picture> Claude Code (CLI)<br />
      <img src=".github/readme/compare/cmux.png" width="20" height="20" alt="" /> cmux<br />
      <img src=".github/readme/compare/claude-squad.png" width="20" height="20" alt="" /> Claude Squad
    </td>
    <td valign="top">A polished visual environment to move between chats, plans, diffs, and previews, not a grid of terminals to watch.</td>
  </tr>
  <tr>
    <td valign="top">An agent harness or workflow engine</td>
    <td valign="top">
      <img src=".github/readme/compare/archon.png" width="20" height="20" alt="" /> Archon<br />
      Ruflo
    </td>
    <td valign="top">An app you tell what you want, not workflows or swarms to set up and maintain yourself.</td>
  </tr>
  <tr>
    <td valign="top">An agent platform in its maker's cloud</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/amp-dark.svg" /><img src=".github/readme/compare/amp.svg" width="20" height="20" alt="" /></picture> Amp<br />
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/devin-dark.svg" /><img src=".github/readme/compare/devin.svg" width="20" height="20" alt="" /></picture> Devin
    </td>
    <td valign="top">On your computer: your projects and their history stay there, and there's no Althar account required.</td>
  </tr>
  <tr>
    <td valign="top">A lab's own app, or one a lab owns</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/claude-dark.svg" /><img src=".github/readme/compare/claude.svg" width="20" height="20" alt="" /></picture> Claude app<br />
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/openai-dark.svg" /><img src=".github/readme/compare/openai.svg" width="20" height="20" alt="" /></picture> ChatGPT app (Codex)<br />
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/cursor-dark.svg" /><img src=".github/readme/compare/cursor.svg" width="20" height="20" alt="" /></picture> Cursor (SpaceX)
    </td>
    <td valign="top">Every lab's agents, on the plans you already pay for, one able to review another's work.</td>
  </tr>
  <tr>
    <td valign="top">An AI editor</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/zed-dark.svg" /><img src=".github/readme/compare/zed.svg" width="20" height="20" alt="" /></picture> Zed<br />
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/copilot-dark.svg" /><img src=".github/readme/compare/copilot.svg" width="20" height="20" alt="" /></picture> VS Code with Copilot
    </td>
    <td valign="top">Where you direct, review, and enjoy working across agents, not an editor with a single agent beside your code.</td>
  </tr>
</table>

## Get started

> [!NOTE]
> **Early-ish.** Althar runs on macOS, Windows, and Linux, and is tested most on macOS and Linux. Things will change, and some will break. [Tell us when they do](https://github.com/AltharIDE/althar/issues), or, in the app, Report a problem (in Help on a Mac, or at the foot of the quick settings), which sends what happened with the app's logs, paths, and repository names hidden. Crash reports go on their own, masked the same way and never with your code, until you turn them off on the first screen or in Settings.

[Download it](https://github.com/AltharIDE/althar/releases/latest) for your system: a `.dmg` for macOS, the installer for Windows, or an AppImage, `.deb`, or `.rpm` for Linux. On a Mac you can use Homebrew instead:

```bash
brew install --cask altharide/tap/althar
```

Open it. The first screen finds the agents on your computer and signs in the ones that aren't yet, each with its own sign-in. Then you pick the repositories your first project works in, and, if you've been using Orca, T3 Code, Paradev, Conductor, Claude Code, or Codex there, choose whether to bring your existing worktrees and conversations along.

<img src="brand/export/screenshots/framed/first-run.jpg" width="100%" alt="The first screen: Your agents. Claude Code, Codex, GitHub Copilot and OpenCode are signed in, each on its own plan, and Kimi Code and Junie aren't on this computer yet." />

Copilot signs in inside Althar, for personal and work accounts, with no Copilot CLI to install; your organization's application and model policies still apply.

Want a hand getting set up? Book 20 minutes with me: [althar.ai/office-hours](https://althar.ai/office-hours). To build it from source instead, see [DEVELOPMENT.md](DEVELOPMENT.md).

## Learn more

| | |
| --- | --- |
| [Design](DESIGN.md) | The visual, motion, copy, and interaction taste Althar holds to |
| [Development](DEVELOPMENT.md) | Set up, run, test, and change the code |
| [Engineering standards](ARCHITECTURE.md) | What every app and package in the repository holds to |
| [Architecture](docs/architecture/README.md) | How Althar is built: a local-first desktop app, with seams for workers, mobile, and a later cloud |
| [Decisions](docs/decisions) | What has been decided, and why |
| [Open questions](docs/open-questions.md) | What hasn't been decided yet |
| [Glossary](docs/glossary.md) | The words the interface uses: project, coordinator, task, lead, step |
| [Thesis](THESIS.md) | What happens to software engineering once coding agents are abundant |
| [Components](packages/ui) | The interface, piece by piece, with every state as a story |
| [Brand](brand) | The mark, lockups, banners, screenshots, and the characters |

## Contributing

The most useful thing you can do right now is use Althar on real work and tell us what breaks, in [an issue](https://github.com/AltharIDE/althar/issues). To change the code, start with [CONTRIBUTING.md](CONTRIBUTING.md). Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md). To report a security problem, see [SECURITY.md](SECURITY.md).

## Licence

Althar is open source under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE).

Claude, ChatGPT, Codex, Gemini, Google, Antigravity, Goose, OpenCode, GitHub, Copilot, JetBrains, Junie, Grok, Kimi, Mistral, Qwen, Cursor, SpaceX, Zed, Visual Studio Code, cmux, Claude Squad, Orca, T3 Code, Paradev, Conductor, Archon, Ruflo, Amp, Devin, GitLab, Bitbucket, Linear, Jira, Trello, and ClickUp are trademarks of their owners. Althar isn't affiliated with or endorsed by them.
