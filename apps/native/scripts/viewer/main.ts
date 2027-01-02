import './language'

/*
 * The language and the system before anything else runs: what the kit reads as its modules load is in them. Imported in
 * one page, the kit's own chunk would run before this one's first line.
 */
void import('./shown')
