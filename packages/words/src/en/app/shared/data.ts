/* What the window says went wrong between it and its home (data). */

/** A call that failed with nothing from the home to say (data/client.ts). */
const client = {
  noAnswer: "Althar's runtime didn't answer. If it keeps happening, restart Althar.",
  changedHome: 'This connection changed its expected home or authority.',
  cancelled: 'The connection was cancelled.',
}

/** A home’s record, watched again after the connection dropped (data/checkedWatch.ts). */
const checkedWatch = {
  historyChanged: 'This home’s history changed. Read a fresh snapshot before continuing.',
  anotherHome: 'This snapshot belongs to another home.',
  disconnected: 'The home disconnected. Its work continues; reconnect to carry on.',
}

/** Opening a home on another computer (data/homeConnection.ts). */
const homeConnection = {
  unavailable: 'File transfers and local previews are not available on this connection.',
  didNotConnect: 'The home did not connect. Check its service and network connection.',
  runtimeDidNotStart: 'The runtime didn’t start.',
  disconnected: 'The home disconnected.',
  unverified: 'The home did not establish a verified connection.',
}

export const data = { client, checkedWatch, homeConnection }
