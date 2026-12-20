export { streamPort, MAX_SOCKET_FRAME, type StreamPort, type ByteStreams } from './stream/streamPort'
export { socketPort, type SocketPort } from './stream/socketPort'
export { authenticateApiClient, AUTH_FRAME_LIMIT, Authenticated, readFrame, type ClientAuthentication } from './stream/authentication'
export { openApiSocket } from './stream/socket'
export { inspectSshHost, openSshConnection } from './ssh/ssh'
export type { SshRuntime, SshSpawn } from './ssh/sshProcess'
export { sshProgram } from './ssh/sshProcess'
export { inspectWslDistro, openWslConnection, wslFailure, type WslRuntime } from './wsl/wsl'
export {
  isWslTarget,
  wslArguments,
  wslCommandArguments,
  wslEnvironment,
  wslProgram,
  wslReleaseInfoArguments,
  wslText,
  wslUpdateArguments,
  WSL_DISTRO,
  WSL_USER,
  type WslConnectionOptions,
  type WslTarget,
} from './wsl/wslArguments'
export { LocalApiEndpoint, readLocalEndpoint } from './client/endpoint'
export { openLocalConnection, openLocalSocket, apiClient, type ApiConnection } from './client/client'
export {
  BridgeOpened,
  BridgeRejected,
  bridgeOpened,
  receiveBridgeIdentity,
  receiveOwnerIdentity,
  socketReady,
  type SshOwner,
} from './ssh/bridgeProtocol'
export { TransportError, TransportReason, transportError } from './stream/errors'
export {
  sshArguments,
  sshClaimArguments,
  sshEnvironment,
  sshReleaseInfoArguments,
  sshUpdateArguments,
  type SshTarget,
  type SshConnectionOptions,
} from './ssh/sshArguments'

export { httpsOrigin, tlsPublicKeyPin, workspaceHttpsAgent, httpsJson, type WorkspaceDial } from './https/https'
export {
  openWorkspaceConnection,
  openHttpsConnection,
  prepareApprovalKeyEnrollment,
  preparePermissionApproval,
  webSocketServer,
  webSocketPort,
  webSocketHeartbeat,
  type WorkspaceWebSocket,
  type RelayRoute,
} from './https/webSocket'

export {
  createDeviceKey,
  signDeviceMessage,
  encodePairingCode,
  decodePairingCode,
  completeDevicePairing,
  type DeviceKey,
} from './https/pairing'
export {
  authoritySignedCertificate,
  issueCertificate,
  newAuthority,
  newKey,
  selfSignedCertificate,
  type CertificateUse,
  type IssueOptions,
  type SelfSigned,
} from './https/selfSigned'

export { untilPortCloses } from './client/lifetime'

export {
  relayBackoff,
  relayLink,
  type RelayAnswer,
  type RelayClient,
  type RelayDoor,
  type RelayLink,
  type RelayLinkEvent,
  type RelayLinkOptions,
  type RelayNodeAddress,
  type PassNeed,
} from './relay/relayLink'
export { RELAY_FRAME_LIMIT, relayKey, relayLinkProof, type RelayKey, type RelayRefusal } from './relay/relayFrames'

export type { HttpsWorkspaceTarget } from '@althar/contracts'

export { installWorkerSnapshot, workerCopyFolder } from './snapshots/workerSnapshot'
