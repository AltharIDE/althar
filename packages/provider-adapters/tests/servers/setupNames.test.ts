import { describe, expect, it } from 'vitest'

import { CLAUDE_TOOL_HOOK_EVENTS, CLAUDE_TOOL_NAMES, tomlProblem } from '../../src/servers/setupNames'

/*
 * What Althar knows of Claude Code and Codex to say a part of the person's own setup won't load where the agent doesn't
 * say so itself: the tools a hook matcher can name, the events that name one, and whether a `config.toml` reads.
 */

describe('what a part of the person’s setup is read against', () => {
  it('names Claude Code’s tools as a hook matcher does, its former names too, each once', () => {
    for (const tool of ['Bash', 'Edit', 'Write', 'Read', 'Task', 'NotebookEdit', 'WebFetch']) expect(CLAUDE_TOOL_NAMES).toContain(tool)
    expect(new Set(CLAUDE_TOOL_NAMES).size).toBe(CLAUDE_TOOL_NAMES.length)
    expect(CLAUDE_TOOL_HOOK_EVENTS).toEqual(['PreToolUse', 'PostToolUse', 'PostToolUseFailure', 'PermissionRequest', 'PermissionDenied'])
  })

  it('says why a config.toml can’t be read, on one line, and nothing of one that can', () => {
    expect(tomlProblem('model = "o3"\n[features]\nweb = true\n')).toBeUndefined()
    const problem = tomlProblem('model = "o3"\n[features\n')
    expect(problem).toBeDefined()
    expect(problem).not.toContain('\n')
    expect(problem?.length).toBeGreaterThan(0)
  })
})
