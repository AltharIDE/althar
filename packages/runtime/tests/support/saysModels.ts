import { agents, type AgentDefinition, type Transport } from '@althar/provider-adapters'

/*
 * An agent that says only what it offers, over ACP: enough of one to be asked its models (`Models`' probe), the same in both
 * languages (apps/runtime/crates/place/tests/agents/says_models.rs). What it offers is the case's.
 */

export interface SaidModel {
  readonly id: string
  readonly name: string
  readonly description?: string
  /** Its efforts there, each an id that is its name too, and the one it starts at. */
  readonly efforts?: ReadonlyArray<string>
  readonly effort?: string
  /** Being put on it fails. */
  readonly refused?: boolean
}

export interface Says {
  readonly models: ReadonlyArray<SaidModel>
  /** The one a session starts on; the first where it isn't said. */
  readonly on?: string
  readonly images?: boolean
  /** It starts no session, saying this. */
  readonly fails?: string
}

interface Asked {
  readonly id?: number | string
  readonly method?: string
  readonly params?: { readonly configId?: string; readonly value?: string }
}

/** One asked, as `says` has it now. */
export const saysModels = (agentId: string, says: Says | undefined): Transport => {
  const definition = Object.values(agents).find((one) => one.id === agentId) as AgentDefinition
  const { model: modelOption, effort: effortOption } = definition.options
  let on = says?.on ?? says?.models[0]?.id
  const select = (id: string, category: string, value: string, options: ReadonlyArray<object>) => ({
    id,
    name: id,
    category,
    type: 'select',
    currentValue: value,
    options,
  })
  const options = () => {
    const current = says?.models.find((one) => one.id === on)
    return [
      ...(on === undefined || says === undefined
        ? []
        : [
            select(
              modelOption,
              'model',
              on,
              says.models.map((one) => ({
                value: one.id,
                name: one.name,
                ...(one.description === undefined ? {} : { description: one.description }),
              })),
            ),
          ]),
      ...(current?.efforts === undefined || effortOption === undefined
        ? []
        : [
            select(
              effortOption,
              'thought_level',
              current.effort ?? current.efforts[0]!,
              current.efforts.map((one) => ({ value: one, name: one })),
            ),
          ]),
    ]
  }
  const modes = [...new Set(Object.values(definition.modes).filter((mode) => typeof mode === 'string'))]
  const answer = (asked: Asked): object => {
    switch (asked.method) {
      case 'initialize':
        return {
          result: {
            protocolVersion: 1,
            agentInfo: { name: 'says-models', version: '1' },
            agentCapabilities: { promptCapabilities: { image: says?.images === true } },
            authMethods: [],
          },
        }
      case 'session/new':
        if (says === undefined || says.fails !== undefined) return { error: { code: -32603, message: says?.fails ?? 'No models here' } }
        return {
          result: {
            sessionId: 'one',
            modes: { currentModeId: modes[0], availableModes: modes.map((id) => ({ id, name: id })) },
            configOptions: options(),
          },
        }
      case 'session/set_config_option': {
        const { configId, value } = asked.params ?? {}
        const model = says?.models.find((one) => one.id === value)
        if (configId === modelOption) {
          if (model === undefined || model.refused === true) return { error: { code: -32602, message: 'Not one of its models' } }
          on = model.id
        }
        return { result: { configOptions: options() } }
      }
      default:
        return { result: {} }
    }
  }
  /** Reads what it is asked and answers it, until whoever asks has gone. */
  const connect = ({ readable, writable }: { readonly readable: ReadableStream<Asked>; readonly writable: WritableStream<object> }) => {
    const [asks, says] = [readable.getReader(), writable.getWriter()]
    const reading = async () => {
      for (let read = await asks.read(); !read.done; read = await asks.read())
        if (read.value.id !== undefined && read.value.method !== undefined)
          await says.write({ jsonrpc: '2.0', id: read.value.id, ...answer(read.value) })
    }
    const closed = reading().catch(() => undefined)
    return { closed, close: () => void asks.cancel().catch(() => undefined) }
  }
  // Only as much of the SDK's agent as a connection asks of one in this process.
  return { _tag: 'InProcess', agent: { _tag: 'InProcessAgent', app: { connect } as never } }
}
