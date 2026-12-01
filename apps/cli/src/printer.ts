import { plainTitle, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'

/*
 * What happens on the thread, as terminal output, from what the API sends any
 * client: the thread as it reads after each change to it, and what the watch
 * hears before the store has it, an agent's message as it streams and what it
 * left running. The message streams as it arrives; everything else is one
 * line, so the record reads top to bottom as it happened.
 */

export interface Printer {
  /** The text to write for what the watch heard; empty when there is nothing to show. */
  heard(event: WatchEvent): string
  /** The text to write for the thread as it reads now: what is new in it since it was last read. */
  read(thread: ThreadSnapshot): string
  /** The text to write once the session was started here, on the agent and model asked for; none for one said already. */
  started(sessionId: string, agentId: string, model?: string): string
  /** The text to write once the person answered the question waiting, here. */
  answered(attentionId: string, decision: 'allow' | 'reject'): string
  /** The question waiting for the person, if there is one. */
  readonly waiting: string | undefined
}

interface Question {
  readonly attentionId: string
  readonly title: string
  readonly reason: string
}

export const printer = (threadId: string): Printer => {
  let streaming = false
  let thinking = false
  // How much of each message has been written, by its item; and the thoughts said already.
  const written = new Map<string, number>()
  const thoughts = new Set<string>()
  // Each tool call said, whether its end was, and whether its refusal was.
  const tools = new Map<string, { readonly ended: boolean; readonly declined: boolean }>()
  // Each plan as it was last said, and the notices said.
  const plans = new Map<string, string>()
  const notices = new Set<string>()
  // The session said to have started, and when its last turn had ended then.
  let session: { readonly id: string; turnEndedAt: string | null } | undefined
  const waiting = new Map<string, Question>()
  const answers = new Set<string>()
  const currentQuestion = () => Array.from(waiting.values()).at(-1)
  // What it left running that has been said: where it answers, and how it ended.
  const said = new Set<string>()

  /** Starts a line of its own, ending a streamed message or the thinking mark first. */
  const line = (text: string) => {
    const before = streaming || thinking ? '\n' : ''
    streaming = false
    thinking = false
    return `${before}${text}\n`
  }
  const question = ({ title, reason }: Question) => line(`? ${title}\n  ${reason} Answer with /allow or /reject [reason].`)

  /** A message's text from `offset`, as far as it hasn't been written. */
  const say = (itemId: string, offset: number, text: string) => {
    const before = written.get(itemId) ?? 0
    if (offset + text.length <= before) return ''
    written.set(itemId, offset + text.length)
    const fresh = text.slice(Math.max(0, before - offset))
    const out = streaming ? fresh : `${thinking ? '\n' : ''}${fresh}`
    streaming = true
    thinking = false
    return out
  }

  /** The thinking mark, once a thought, and once while the agent goes on thinking. */
  const think = (itemId: string) => {
    if (thoughts.has(itemId)) return ''
    thoughts.add(itemId)
    if (thinking) return ''
    thinking = true
    if (!streaming) return '· thinking'
    streaming = false
    return '\n· thinking'
  }

  const started = (sessionId: string, agentId: string, model: string | null, turnEndedAt: string | null = null) => {
    if (session?.id === sessionId) return ''
    session = { id: sessionId, turnEndedAt }
    return line(`● ${agentId}${model === null ? '' : ` (${model})`} started.`)
  }
  const startedOn = (now: NonNullable<ThreadSnapshot['session']>) => started(now.id, now.agentId, now.model, now.turnEndedAt)

  const item = (one: ThreadSnapshot['items'][number]): string => {
    switch (one.kind) {
      case 'agent_message':
        return say(one.id, 0, one.content.text)
      case 'agent_thought':
        return think(one.id)
      case 'tool_call': {
        const was = tools.get(one.id)
        const title = plainTitle(one.content.title)
        const ended = one.content.status === 'completed' || one.content.status === 'failed'
        let out = was === undefined ? line(`→ ${title}`) : ''
        if (one.content.declined && was?.declined !== true) out += line('  rejected')
        if (ended && was?.ended !== true) out += line(`  ${one.content.status === 'completed' ? '✓' : '✗'} ${title}`.trimEnd())
        tools.set(one.id, { ended: ended || was?.ended === true, declined: one.content.declined || was?.declined === true })
        return out
      }
      case 'plan': {
        const plan = [
          'Plan:',
          ...one.content.entries.map((entry) => `  ${entry.status === 'completed' ? '✓' : '·'} ${entry.content}`),
        ].join('\n')
        if (plans.get(one.id) === plan) return ''
        plans.set(one.id, plan)
        return line(plan)
      }
      case 'notice': {
        if (notices.has(one.id)) return ''
        notices.add(one.id)
        // What the agent warns of, or what went wrong, with a mark of its own; Althar's own news as the session's lines are.
        return line(`${one.content.source === 'runtime' && one.content.severity === 'info' ? '●' : '!'} ${one.content.title}`)
      }
      default:
        // What the person said is theirs already, on their own screen; the rest is the window's to show.
        return ''
    }
  }

  /** Questions that went, said where they were withdrawn rather than answered here, then those that came. */
  const asked = (thread: ThreadSnapshot) => {
    const open = new Map(thread.attention.map((request) => [request.id, request]))
    let out = ''
    for (const attentionId of waiting.keys()) {
      if (open.has(attentionId)) continue
      const wasCurrent = currentQuestion()?.attentionId === attentionId
      waiting.delete(attentionId)
      if (!answers.delete(attentionId)) out += line('? The question was withdrawn.')
      const next = wasCurrent ? currentQuestion() : undefined
      if (next !== undefined) out += question(next)
    }
    for (const request of thread.attention) {
      if (waiting.has(request.id)) continue
      const asking = { attentionId: request.id, title: request.title, reason: request.reason }
      waiting.set(request.id, asking)
      out += question(asking)
    }
    return out
  }

  const read = (thread: ThreadSnapshot): string => {
    if (thread.threadId !== threadId) return ''
    const now = thread.session
    let out = session === undefined && now !== null ? startedOn(now) : ''
    for (const one of thread.items) out += item(one)
    if (session !== undefined && now?.id === session.id && now.turnEndedAt !== null && now.turnEndedAt !== session.turnEndedAt) {
      session.turnEndedAt = now.turnEndedAt
      out += line('— turn ended')
    }
    if (session !== undefined && now?.id !== session.id) {
      session = undefined
      out += line('● The session ended.')
      if (now !== null) out += startedOn(now)
    }
    return out + asked(thread)
  }

  const heard = (event: WatchEvent): string => {
    // What Althar runs of the project itself, its terminals, what the plans have left, and other threads are the window's to show.
    if (!('threadId' in event) || event.threadId !== threadId) return ''
    switch (event._tag) {
      case 'Streaming':
        if (event.kind === 'agent_message') return say(event.itemId, event.offset ?? 0, event.text)
        if (event.kind === 'agent_thought') return think(event.itemId)
        return ''
      // What it left running, once each: where it answers, and how it ended by itself.
      case 'Background':
        return event.background
          .flatMap((left) => {
            const serving = left.url !== null && !said.has(`url:${left.id}`)
            const ended = left.ended !== null && !said.has(`ended:${left.id}`)
            if (serving) said.add(`url:${left.id}`)
            if (ended) said.add(`ended:${left.id}`)
            return [
              ...(serving ? [line(`● ${left.command} answers at ${left.url}`)] : []),
              ...(ended ? [line(`● ${left.command} ${left.ended?.code == null ? 'ended' : `exited ${left.ended.code}`}`)] : []),
            ]
          })
          .join('')
      // A change is read again whole (`read`); a command's output and how full the context is are the window's to show.
      default:
        return ''
    }
  }

  return {
    heard,
    read,
    started: (sessionId, agentId, model) => (sessionId === '' ? '' : started(sessionId, agentId, model ?? null)),
    answered: (attentionId, decision) => {
      answers.add(attentionId)
      return decision === 'allow' ? line('  allowed') : ''
    },
    get waiting() {
      return currentQuestion()?.attentionId
    },
  }
}
