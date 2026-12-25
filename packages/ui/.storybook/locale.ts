import { setLocale } from '@althar/words'

/* A story in another language, to see its words there: add `&althar-locale=pseudo`, or a locale's tag, to its frame's address. */

const asked = new URLSearchParams(window.location.search).get('althar-locale')
if (asked !== null) setLocale(asked)
