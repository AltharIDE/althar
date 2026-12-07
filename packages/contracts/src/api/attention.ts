import { RpcGroup } from 'effect/rpc'
import { HeardAttention } from '../attention/attention'
import { ClientAuthority, stream } from './rpc'

/** A native host can subscribe without constructing the desktop's complete client. Uses the same authenticated API. */
export const AttentionApi = RpcGroup.make(stream('WatchAttention', {}, HeardAttention, { socket: true })).middleware(ClientAuthority)
