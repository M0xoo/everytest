// Loaded into the Node of both tools: the made-up names and texts of a test are the same in each run, so that what was typed can be compared.
const { random } = Math;
Math.random = () => (new Error().stack.includes('@faker-js') ? 0.4711 : random());
