# Scripted agent tests

The real agent programs, started over ACP as Althar starts them, with a scripted stand-in for their model: a server on
this computer that gives the same prewritten answers every time. What is measured is how Althar and each harness work
together, never how clever a model is. No account, no key and no sign-in is used, and nothing costs anything.

```sh
bun run scripted                              # OpenCode, Qwen Code and Copilot CLI, each probe 5 times (about 25 minutes)
bun run scripted opencode --runs 2            # one agent, fewer runs
bun run scripted qwen-code --probes mcp,limit # some probes
bun run scripted copilot --add                # into the results already there, an agent or a few probes at a time
bun run scripted --out before.json            # where the results go (default .scripted/results.json)
bun run scripted:compare before.json after.json   # what broke, what got better; exits 1 where anything broke
```

`ALTHAR_SCRIPTED_TRACE=<folder>` keeps every request each run's model was sent and what it answered.

## How it fits together

```mermaid
flowchart LR
  run[run.ts] --> probes[probes.ts]
  probes -->|connect, as the runtime does| agent[the agent, a pinned copy]
  agent -->|chat completions| model[model/server.ts, a script's answers]
  agent -->|MCP over HTTP| tools[toolServer.ts, Althar's stand-in tool]
  agent --> place[a fresh home and repository]
  probes -->|what happened on disk and on the wire| results[results.json and the table]
```

- `install.ts` installs each agent at a pinned version into `.scripted/tools` (git-ignored): a release Althar itself
  downloads, checked against GitHub's sha256, or an npm package with its install scripts off.
- `standIns.ts` says, for each agent, its pin and the settings a person would write to use a provider of their own.
- `subject.ts` starts the agent from its registry entry (launch, session environment, without the person's own tools)
  in a throwaway home and repository, after cutting the runner's own environment down so nothing of the person's is seen.
- `model/` is the stand-in model. `protocol.ts` is what a wire format has to do; `chatCompletions.ts` is OpenAI's chat
  completions. Anthropic's Messages and OpenAI's Responses are each one more `Protocol`. `scripts.ts` holds the scripts:
  a tool is found among those the agent offered, by the shape of its input, and never by a name written here.
- `probes.ts` holds the probes and what passes; `results.ts` the results' shape, the table and the comparison.

## Verdicts

5 of 5 is a pass. 1 to 4 of 5 is flaky, never a pass. 0 is a failure. An agent that can't be stood before the stand-in
is "not testable", with its reason. What passes is decided by what happened on this computer: a marker file, the
repository's status, a call that arrived at the tool server, a process still alive.

## Adding an agent

Give it an entry in `standIns.ts`: its pin, the settings that name the stand-in as its provider, and how its model
option names a model. Where it speaks another protocol, add that to `model/` first.
