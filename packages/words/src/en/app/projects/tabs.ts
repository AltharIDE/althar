/** The bar of tabs over every screen. */
const tabsFrame = {
  /** A page's tab, before it has a title or an address. */
  page: 'Page',
}

/** The peek of how hard the computer works. */
const load = {
  althar: 'Althar',
  coordinator: 'Coordinator',
  defaultBranch: 'Default branch',
  /** The meter's words for the workspace it reads, by its name. */
  meter: (machine: string) => ({ machine, peek: `${machine}’s load` }),
  /** Memory held, in the unit that fits it. */
  gigabytes: (amount: number) => `${amount} GB`,
  megabytes: (amount: number) => `${amount} MB`,
}

const projectTabs = {
  /** A new project's tab, before it is named. */
  newProject: 'New project',
}

export const tabs = { tabsFrame, load, projectTabs }
