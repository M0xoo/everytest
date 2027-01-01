// What Cypress 11 took out of `mount` and Cypress 13 still answers with an error. Later versions know nothing of it.
export const isOld = Number.parseInt(Cypress.version, 10) < 14;

export const gone = (path) => () => Cypress.utils.throwErrByPath(`mount.${path}`);

export const refuseStyles = (options) => {
  if (!isOld) return;
  for (const name of ['cssFile', 'cssFiles', 'style', 'styles', 'stylesheet', 'stylesheets']) {
    if (options[name]) Cypress.utils.throwErrByPath('mount.removed_style_mounting_options', name);
  }
};
