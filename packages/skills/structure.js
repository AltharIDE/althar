/*
 * The package's structure table (lint/tables.js): the files allowed at the root of src/, each an entry point, and the
 * folders its code lives in, each with what it holds.
 */
export const structure = {
  root: 'packages/skills/src',
  file: 'packages/skills/structure.js',
  entries: [
    {
      path: 'index.ts',
      purpose: "The package's one entry: skills, their store, adding one from GitHub, a run's skills and the repository guard",
    },
  ],
  folders: [
    {
      path: 'skill',
      purpose:
        'A skill as files: their hash, its SKILL.md front matter, what counts as executable, the rules it is checked by, and text that would have an agent push',
    },
    {
      path: 'store',
      purpose:
        'The content-addressed store and installs.json, the file system as it uses it, a store an older Althar wrote, and the two ways an operation fails',
    },
    {
      path: 'github',
      purpose:
        'Adding a skill from GitHub: resolving a ref and fetching its folder, and the review card, approving, updating, rolling back and removing',
    },
    { path: 'runs', purpose: 'The skills a run is given, and its read-only copy of them outside every project' },
    { path: 'guard', purpose: 'The repository boundary: protected paths and the per-project settings' },
  ],
}
