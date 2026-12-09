import { readFileSync } from 'node:fs'
import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { Client, credentials } from '@grpc/grpc-js'

import { HomeFrameSchema, WorkerControlService, WorkerFrameSchema } from '../src/index.ts'

/** A worker speaking the control protocol (diagnostics, project runs) to a workspace's listener, with the stream open for `open` ms. */
export const testControlWorker = (port: number, path: (file: string) => string, certificate = 'enrolled', open = 10_000) => {
  const read = (file: string) => readFileSync(path(file))
  const tls = credentials.createSsl(read('home-ca.pem'), read(certificate + '.key'), read(certificate + '.pem'))
  const client = new Client('localhost:' + port, tls)
  const raw = (bytes: Buffer): Buffer => bytes
  const method = `/${WorkerControlService.typeName}/${WorkerControlService.method.connect.name}`
  const call = client.makeBidiStreamRequest(method, raw, raw, { deadline: Date.now() + open })
  const messages = call[Symbol.asyncIterator]()
  const send = (frame: MessageInitShape<typeof WorkerFrameSchema>) =>
    call.write(Buffer.from(toBinary(WorkerFrameSchema, create(WorkerFrameSchema, frame))))
  /** The workspace's next frame; undefined once it ends the stream. */
  const next = async () => {
    const message = await messages.next()
    return message.done === true ? undefined : fromBinary(HomeFrameSchema, message.value as Buffer).payload
  }
  return {
    send,
    read: next,
    close: () => {
      call.cancel()
      client.close()
    },
  }
}
