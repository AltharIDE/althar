/* Code hosts and trackers, workspaces on other computers and in WSL, workers and phones (features/connections, workspaces, phones, elsewhere, repositories, shared/computers, relay, account). */

import { computers } from './computers'
import { connect } from './connect'
import { workspaces } from './workspaces'
import { places } from './places'
import { wslWords } from './wsl'

export const connections = { ...connect, ...workspaces, ...computers, ...places, ...wslWords }
