/* Code hosts and trackers, workspaces on other computers, workers and phones (features/connections, workspaces, phones, elsewhere, repositories, shared/computers, relay, account). */

import { computers } from './computers'
import { connect } from './connect'
import { workspaces } from './workspaces'
import { places } from './places'

export const connections = { ...connect, ...workspaces, ...computers, ...places }
