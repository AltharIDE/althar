/* What the window says went wrong between it and its home (data). */

/** A call that failed with nothing from the workspace to say (data/client.ts). */
const client = {
  noAnswer: "Althar's runtime didn't answer. If it keeps happening, restart Althar.",
  /** The same, where the disk Althar keeps everything on has no room left. */
  diskFull: 'This computer’s disk is full, so Althar couldn’t save that. Free some space, then try again.',
  changedWorkspace: 'This connection changed its expected workspace or authority.',
  cancelled: 'The connection was cancelled.',
}

/** A workspace’s record, watched again after the connection dropped (data/checkedWatch.ts). */
const checkedWatch = {
  historyChanged: 'This workspace’s history changed. Read a fresh snapshot before continuing.',
  anotherWorkspace: 'This snapshot belongs to another workspace.',
  disconnected: 'The workspace disconnected. Its work continues; reconnect to carry on.',
}

/** Opening a workspace on another computer (data/workspaceConnection.ts). */
const workspaceConnection = {
  unavailable: 'File transfers and local previews are not available on this connection.',
  didNotConnect: 'The workspace did not connect. Check its service and network connection.',
  runtimeDidNotStart: 'The runtime didn’t start.',
  disconnected: 'The workspace disconnected.',
  unverified: 'The workspace did not establish a verified connection.',
}

export const data = { client, checkedWatch, workspaceConnection }
