/* Code hosts and trackers, homes on other computers, workers and phones (features/connections, homes, phones, elsewhere, repositories, shared/computers, relay, account). */

import { computers } from './computers'
import { connect } from './connect'
import { homes } from './homes'
import { places } from './places'

export const connections = { ...connect, ...homes, ...computers, ...places }
