import { locale, setLocale } from '@althar/words'

/*
 * The window's language, as the main process chose it, put in use before anything draws. Each entry imports this
 * first: what the app and the kit read at a module's top level is read in the language set by then.
 */

setLocale(window.althar.language?.() ?? 'en')
document.documentElement.lang = locale === 'pseudo' ? 'en' : locale
