import { locale, setLocale } from '@althar/words'

/* The app's language, from the page's address, in use before anything the kit reads at a module's top level is read. */
setLocale(new URLSearchParams(location.search).get('locale') ?? 'en')
document.documentElement.lang = locale === 'pseudo' ? 'en' : locale
