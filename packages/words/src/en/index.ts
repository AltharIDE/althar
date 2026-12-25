/*
 * English, the source of every other locale: a locale holds what this does, key for key (`Words`). Each area's words
 * are in a file of their own, so a new word lands beside those like it.
 */

import { app } from './app/index'
import { errors } from './errors/index'
import { kit } from './kit/index'
import { main } from './main/index'

export const en = {
  /** How this locale's numbers and dates are written, as Intl reads it. */
  tag: 'en-GB',
  errors,
  kit,
  app,
  main,
}
