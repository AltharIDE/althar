import { pipePort, type SpeechPort } from '../speech/pipe'
import { ComputerProblem, nativeComputer } from './native'
import type { NativeCall, NativeReply } from './protocol'

/* Electron's main starts it with a port of its own; the native app, with pipes. */
const port: SpeechPort =
  (process.parentPort as typeof process.parentPort | undefined) ?? pipePort(process.stdin, process.stdout, () => process.exit(0))

let computer: ReturnType<typeof nativeComputer> | undefined
port.on('message', ({ data }) => {
  const { id, call } = data as { readonly id: string; readonly call: NativeCall }
  void Promise.resolve()
    .then(() => {
      computer ??= nativeComputer()
      return computer.run(call)
    })
    .then(
      (value) => port.postMessage({ id, value } satisfies NativeReply),
      (error: unknown) => {
        // Native library errors can carry screen content. Only send messages from our own validation and controlled driver branches.
        const message =
          error instanceof ComputerProblem
            ? error.message
            : 'The native driver could not complete that call. Check the app before retrying.'
        port.postMessage({ id, error: message } satisfies NativeReply)
      },
    )
})
