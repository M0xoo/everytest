const path = require('path');

export function greet() {
  return `/${path.basename(__filename)}`;
}
