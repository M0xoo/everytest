// Command lines for `cypress run`, which mean the same to `everytest check`. They begin in the folder above.
const ALL = ['--project', 'options', '--config-file', 'other.config.js'];
const VARIABLES = 'both=said,word=a word,number=12,yes=true,no=false,empty=,address=http://localhost:4600/?a=1,list=[1,2],object={"a":1,"b":[2]}';

export const lines = (version) => [
  [...ALL, '--headless', '--spec', 'options/cypress/e2e/a.cy.js', '--config', 'viewportWidth=800,viewportHeight=500,requestTimeout=1234', '--env', VARIABLES, ...(Number.parseInt(version, 10) >= 16 ? ['--expose', 'stage=test,level=3'] : [])],
  [...ALL, '-s', 'options/cypress/e2e/deep/*.cy.js,options/cypress/e2e/b.cy.js', '-c', '{"retries":{"runMode":1,"openMode":0}}'],
  [...ALL, '--spec', 'options/cypress/e2e/{b,deep/d}.cy.js', '--e2e', '--quiet'],
  [...ALL, '--spec', 'options/cypress/e2e/reported.cy.js', '--reporter', './reporter.js', '--reporter-options', 'one=1,two=a word,yes=true'],
  [...ALL, '--spec', 'options/cypress/e2e/{b,deep/d}.cy.js', '-r', './reporter.js', '-o', '{"one":{"two":[2]}}'],
  // The second of these reads what the reporters of the first have written.
  [...ALL, '--spec', 'options/cypress/e2e/{b,reported}.cy.js', '--reporter', 'cypress-multi-reporters', '--reporter-options', 'configFile=reporters.json'],
  [...ALL, '--spec', 'options/cypress/e2e/written.cy.js'],
  // The last one shows a window.
  [...ALL, '--spec', 'options/cypress/e2e/b.cy.js', '--headed'],
];
