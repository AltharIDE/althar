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
  A calm, fast place to build with coding agents. Tell the coordinator what you want; it plans the work, hands it to agents, has another lab's model review each change, and comes back only when your judgment is needed.
</p>

<p align="center">
  <a href="https://github.com/AltharIDE/althar/releases/latest"><b>Download</b></a> ·
  <a href="https://althar.ai"><b>Website</b></a> ·
  <a href="#get-started"><b>Get started</b></a> ·
  <a href="#where-it-stands"><b>Where it stands</b></a> ·
  <a href="CONTRIBUTING.md"><b>Contributing</b></a>
</p>

<p align="center">
  <sub>Open source · Your own agents and plans · Runs on your computer · macOS, Windows and Linux</sub>
</p>

<br />

<img src="brand/export/screenshots/framed/project-home.jpg" width="100%" alt="A project's home: you ask for a fix to the VAT rate on EU invoices and the coordinator answers with a plan, one agent implementing and another reviewing, starting on its own. Beside it, the board: what's up next, what's running, and what needs you." />

## Why Althar

You live in your tools all day, so how they look and feel matters. Most agent software gets louder as you do more: terminal grids, thread sidebars, constant prompts, and you in the middle ferrying context from one chat to the next.

Althar is built to stay quiet as the work grows ([`DESIGN.md`](DESIGN.md)).

- **Crafted to stay calm.** Warm palette, clear typography, instant transitions and no sidebars. Every press shows at once, and moving between conversations, diffs, canvases and previews keeps your place and your draft.
- **Coordinate, don't relay.** The coordinator knows your repositories, rules and past decisions. It breaks an ask into tasks, pairs each lead with a reviewer, and carries context forward without you copying notes between threads.
- **Guarded attention.** Routine commands run unasked. Only genuine decisions or irreversible actions reach **Needs you**.
- **Meet your setup where it is.** Start from a Claude Code plan or a company Copilot seat, or bring existing worktrees, setup configs and threads straight in from Orca, T3 Code, Paradev and Conductor.

## Features

<table>
  <tr>
    <td width="36%" valign="middle">

### Coordinator

Tell it what you want, as you would a teammate. It knows your repositories, rules and past decisions, splits the work into tasks, picks an agent and a model to lead each, and starts them unless you change or hold it.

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

### One board

Up next, running, needs you, settled: every task and aside in the project, whichever lab's agent has it. Move across conversations in one keystroke, and inspect finished work in **Needs you** with its diff, checks and screenshots of it working.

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

### Workers <sup><kbd>early access</kbd></sup>

Add a Linux machine of yours as a worker, and your tasks' agents run there instead of on your laptop, with their setup, tests and dev servers. Their work comes back as commits.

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

Work that starts itself, at set times or every hour, such as a review of each new pull request. It runs on your computer while Althar is open, once you turn it on.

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

Add a skill once, and Claude Code, Codex and OpenCode all get it, in the roles and projects you pick. MCP servers work the same way.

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

Leads draw pages, mockups and diagrams side by side. Comment on a version, and the next one answers it.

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

Dictate to the coordinator or any task, transcribed on your computer.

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

### Always in reach

Round the notch or in the menu bar on a Mac, in the tray on Windows and Linux: answer a permission or open a pull request when something needs you, without leaving what you're in.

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
- **Bring in existing work.** Moving from Orca, T3 Code, Paradev or Conductor brings over your worktrees, setup files (`orca.yaml`, `t3.json`, `.paradev/config.toml`, `conductor.json`) and Claude Code or Codex threads, read-only, without touching those tools' stores.
- **See it running.** Run the project from the window, with no agent. The page a task builds opens beside it, in a browser session of its own, and the lead tries its work there.
- **A task as a graph.** A lane for each agent and a card for each step, round after round until the review passes.
- **Review pull requests.** Paste a pull request's link and ask: a lead reads a copy of it, runs nothing of it, and drafts a review you post in one press.
- **Presets.** Start work as a chat, a prototype, a small change, a full change or a pull request review, and change any part of it later, such as its reviewer or how it ends, by saying so.
- **Your tracker.** Issues come in from Linear, Jira, Trello, ClickUp or GitHub; pull requests go out to GitHub, GitLab or Bitbucket.
- **Merge line.** Pull requests merge one at a time, in the order you asked, or through the host's own merge queue.
- **Asks only before what can't be undone.** Agents work without asking about each command; a force push, a release or a push to the default branch waits for you. Your project's rules can ask about more.

## Where it stands

More agents running in parallel means more context switching. Keeping a clear head across a dozen moving tasks is an unsolved problem across the whole space, not only in Althar.

What is solid today, and where we are still building:

- **Scaling concurrency.** One laptop comfortably runs around ten isolated tasks before builds and dev servers contend for memory. Linux workers (in early access) and pooled remote hosts ([ADR-103](docs/decisions/proposed/103-projects-live-locally-or-on-a-host-and-place-work-in-pools.md)) are in progress to push that ceiling much higher.
- **Mobile.** An iOS and Android companion for checking progress, reviewing outputs and answering blocked tasks away from your desk is in beta, not in the stores yet.
- **Verification.** Tasks return with cross-lab review findings, diffs, checks and persistent screenshot or GIF galleries. The foundation works well; making proof faster to scan and harder for subtle regressions to slip past is ongoing work.
- **Triage.** Althar pulls issues in from your tracker once you know what to build, but sorting, deduplicating and shaping an incoming backlog before work starts is still thin.

## Bring the agents you already pay for.

Althar runs each one under your own sign-in: your Claude plan, your ChatGPT plan, your Copilot seat, your keys. No new account, no new bill, nothing of ours between you and the model.

Switch labs whenever you like: your projects, their history and their decisions stay with you, on your computer.

The agents below are built in. Soon, other agents that speak the [Agent Client Protocol](https://agentclientprotocol.com) will join from Settings too.

<table>
  <tr>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/claude-code-dark.svg" />
        <img src=".github/readme/agents/claude-code.svg" width="48" alt="" />
      </picture><br />
      <b>Claude Code</b><br />
      Claude Pro, Max, Team or Enterprise, or an API key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/codex-dark.svg" />
        <img src=".github/readme/agents/codex.svg" width="48" alt="" />
      </picture><br />
      <b>Codex</b><br />
      ChatGPT Plus, Pro, Business or Enterprise, or an API key
    </td>
    <td width="20%" align="center" valign="top">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/readme/agents/copilot-dark.svg" />
        <img src=".github/readme/agents/copilot.svg" width="48" alt="" />
      </picture><br />
      <b>GitHub Copilot</b><br />
      Copilot Pro, Pro+, Business or Enterprise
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
      Other ACP agents, from the ACP registry, such as Cursor, Gemini CLI or Goose, or your own command, once each passes a check that it asks before it acts (<a href="docs/decisions/agents.md#which-agents-join">which, and why</a>)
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
    <td valign="top">A terminal agent or manager</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/claude-dark.svg" /><img src=".github/readme/compare/claude.svg" width="20" height="20" alt="" /></picture> Claude Code<br />
      <img src=".github/readme/compare/cmux.png" width="20" height="20" alt="" /> cmux<br />
      <img src=".github/readme/compare/claude-squad.png" width="20" height="20" alt="" /> Claude Squad
    </td>
    <td valign="top">A project you talk to and a calm board to read from, not a grid of terminals to watch.</td>
  </tr>
  <tr>
    <td valign="top">An agent workspace or chat app</td>
    <td valign="top">
      <img src=".github/readme/compare/t3code.png" width="20" height="20" alt="" /> T3 Code<br />
      Orca<br />
      Paradev<br />
      <img src=".github/readme/compare/conductor.png" width="20" height="20" alt="" /> Conductor
    </td>
    <td valign="top">A coordinator that splits the work into reviewed tasks and hands them out, not threads you steer and ferry context between yourself. Existing worktrees and threads come over in one click.</td>
  </tr>
  <tr>
    <td valign="top">An agent harness or workflow engine</td>
    <td valign="top">
      <img src=".github/readme/compare/archon.png" width="20" height="20" alt="" /> Archon<br />
      Ruflo
    </td>
    <td valign="top">An app you tell what you want, not workflows or swarms to set up and run yourself.</td>
  </tr>
  <tr>
    <td valign="top">An agent platform in its maker's cloud</td>
    <td valign="top">
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/amp-dark.svg" /><img src=".github/readme/compare/amp.svg" width="20" height="20" alt="" /></picture> Amp<br />
      <picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme/compare/devin-dark.svg" /><img src=".github/readme/compare/devin.svg" width="20" height="20" alt="" /></picture> Devin
    </td>
    <td valign="top">On your computer: your projects and their history stay there, and there's no Althar account.</td>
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
    <td valign="top">Where you direct and review the work, not an editor with an agent beside your code.</td>
  </tr>
</table>

## Get started

> [!NOTE]
> **Early-ish.** Althar runs on macOS, Windows and Linux, and is tested most on macOS and Linux. Things will change, and some will break. [Tell us when they do](https://github.com/AltharIDE/althar/issues), or, in the app, Report a problem (in Help on a Mac, or at the foot of the quick settings), which sends what happened with the app's logs, paths and repository names hidden. Crash reports go on their own, masked the same way and never with your code, until you turn them off on the first screen or in Settings.

[Download it](https://github.com/AltharIDE/althar/releases/latest) for your system: a `.dmg` for macOS, the installer for Windows, or an AppImage, `.deb` or `.rpm` for Linux. On a Mac you can use Homebrew instead:

```bash
brew install --cask altharide/tap/althar
```

Open it. The first screen finds the agents on your computer and signs in the ones that aren't yet, each with its own sign-in. Pick your repositories, and if you already have worktrees or threads from Orca, T3 Code, Paradev, Conductor, Claude Code or Codex, bring them in with a click.

<img src="brand/export/screenshots/framed/first-run.jpg" width="100%" alt="The first screen: Your agents. Claude Code, Codex, GitHub Copilot and OpenCode are signed in, each on its own plan, and Kimi Code and Junie aren't on this computer yet." />

Copilot signs in inside Althar, for personal and work accounts, with no Copilot CLI to install; your organization's application and model policies still apply.

Want a hand getting set up? Book 20 minutes with me: [althar.ai/office-hours](https://althar.ai/office-hours). To build it from source instead, see [DEVELOPMENT.md](DEVELOPMENT.md).

## Learn more

| | |
| --- | --- |
| [Design](DESIGN.md) | The visual, motion, copy and interaction standards Althar holds to |
| [Development](DEVELOPMENT.md) | Set up, run, test and change the code |
| [Engineering standards](ARCHITECTURE.md) | What every app and package in the repository holds to |
| [Architecture](docs/architecture/README.md) | How Althar is built: a local-first desktop app, with seams for workers, mobile and a later cloud |
| [Decisions](docs/decisions) | What has been decided, and why |
| [Open questions](docs/open-questions.md) | What hasn't been decided yet |
| [Glossary](docs/glossary.md) | The words the interface uses: project, coordinator, task, lead, step |
| [Thesis](THESIS.md) | What happens to software engineering once coding agents are abundant |
| [Components](packages/ui) | The interface, piece by piece, with every state as a story |
| [Brand](brand) | The mark, lockups, banners, screenshots and the characters |

## Contributing

The most useful thing you can do right now is use Althar on real work and tell us what breaks, in [an issue](https://github.com/AltharIDE/althar/issues). To change the code, start with [CONTRIBUTING.md](CONTRIBUTING.md). Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md). To report a security problem, see [SECURITY.md](SECURITY.md).

## Licence

Althar is open source under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE).

Claude, ChatGPT, Codex, Gemini, Google, Antigravity, Goose, OpenCode, GitHub, Copilot, JetBrains, Junie, Grok, Kimi, Mistral, Qwen, Cursor, SpaceX, Zed, Visual Studio Code, cmux, Claude Squad, Orca, T3 Code, Paradev, Conductor, Archon, Ruflo, Amp, Devin, GitLab, Bitbucket, Linear, Jira, Trello and ClickUp are trademarks of their owners. Althar isn't affiliated with or endorsed by them.
