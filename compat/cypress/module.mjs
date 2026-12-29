// What `cypress.config` gets when it asks for `cypress`: the parts that only describe a project.
const later = (name) => () => {
  throw new Error(`cypress.${name}() starts Cypress itself; use \`everytest check\``);
};
export const defineConfig = (config) => config;
export const defineComponentFramework = (framework) => framework;
export const run = later('run');
export const open = later('open');
export const cli = { parseRunArguments: later('cli.parseRunArguments') };
export default { defineConfig, defineComponentFramework, run, open, cli };
