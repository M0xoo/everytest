// Starts one of our programs, unless this Node cannot load files the way they need. Who started it says so then.
// usage: node start.cjs <program> [argument...]
const { registerHooks, stripTypeScriptTypes } = require('node:module');
const { pathToFileURL } = require('node:url');

if (registerHooks && stripTypeScriptTypes) {
  process.argv.splice(1, 1);
  import(pathToFileURL(process.argv[1]).href);
} else {
  process.exitCode = 1;
}
