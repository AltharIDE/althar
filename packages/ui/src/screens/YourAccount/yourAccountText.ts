import { type Words, words } from '@althar/words'

import { device } from '../../foundations/device'

/*
 * What Settings › Your account says: the person's profile, the ways they sign in, where they're signed in, deleting the
 * account, and signed out, by their choice or not. One table, so each part reads its words from it and a screen that
 * puts them together can say a few its own way.
 */

export type YourAccountText = ReturnType<Words['kit']['screens']['yourAccount']>

export const yourAccountText: YourAccountText = words.kit.screens.yourAccount(device)
