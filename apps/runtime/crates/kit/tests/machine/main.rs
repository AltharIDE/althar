//! The kit's processes, with real processes (packages/runtime/tests/kit/machine and
//! packages/provider-adapters/tests/processes): commands started in lanes, trees stopped in stages, processes Althar
//! doesn't run stopped with their groups, and the computer's processes read, their starts written as the TypeScript
//! writes them. Unix's run here and on macOS; Windows' only on Windows.

#[cfg(target_os = "linux")]
mod cgroups;
mod groups;
mod ports;
mod pressure;
mod reader;
mod spawner;
mod stopping;
mod support;
mod terminal;
